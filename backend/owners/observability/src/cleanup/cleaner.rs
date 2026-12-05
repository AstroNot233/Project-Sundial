// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use super::scan::{SweepCursor, sweep_root_with_cursor};
use super::{ActiveFiles, LogMetrics, RetentionPolicy, SweepReport};

struct CleanerShared {
    trigger: CleanerTrigger,
    stopping: Arc<AtomicBool>,
    exited: Mutex<Receiver<()>>,
    join: Mutex<Option<JoinHandle<()>>>,
    last_report: Arc<Mutex<SweepReport>>,
    initial: Arc<(Mutex<bool>, Condvar)>,
}

/// A dedicated retention thread with startup, periodic and explicit triggers.
#[derive(Clone)]
pub struct CleanerHandle {
    shared: Arc<CleanerShared>,
}

/// A non-blocking trigger handed to the writer for post-rotation sweeps.
#[derive(Clone)]
pub struct CleanerTrigger {
    wake: SyncSender<()>,
}

impl CleanerTrigger {
    pub fn trigger_sweep(&self) {
        let _ = self.wake.try_send(());
    }
}

impl CleanerShared {
    fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        self.trigger.trigger_sweep();
    }
}

impl Drop for CleanerShared {
    fn drop(&mut self) {
        self.stop();
    }
}

impl CleanerHandle {
    pub(crate) fn start(
        root: PathBuf,
        policy: RetentionPolicy,
        active: Arc<ActiveFiles>,
        metrics: LogMetrics,
    ) -> std::io::Result<Self> {
        let (wake, receiver) = mpsc::sync_channel(1);
        let (exit_signal, exited) = mpsc::sync_channel(0);
        let stopping = Arc::new(AtomicBool::new(false));
        let last_report = Arc::new(Mutex::new(SweepReport::default()));
        let initial = Arc::new((Mutex::new(false), Condvar::new()));
        let thread_report = Arc::clone(&last_report);
        let thread_initial = Arc::clone(&initial);
        let thread_stopping = Arc::clone(&stopping);
        let join = thread::Builder::new()
            .name("axlauncher-log-cleaner".to_owned())
            .spawn(move || {
                cleaner_loop(
                    receiver,
                    &root,
                    &policy,
                    &active,
                    CleanerLoopContext {
                        last_report: &thread_report,
                        initial: &thread_initial,
                        stopping: &thread_stopping,
                        metrics: &metrics,
                    },
                );
                drop(exit_signal);
            })?;
        Ok(Self {
            shared: Arc::new(CleanerShared {
                trigger: CleanerTrigger { wake },
                stopping,
                exited: Mutex::new(exited),
                join: Mutex::new(Some(join)),
                last_report,
                initial,
            }),
        })
    }

    pub(crate) fn trigger(&self) -> CleanerTrigger {
        self.shared.trigger.clone()
    }

    pub fn last_report(&self) -> SweepReport {
        self.shared
            .last_report
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Waits until the startup sweep on the cleaner thread has completed.
    pub fn wait_for_initial_sweep(&self, timeout: Duration) -> bool {
        let (done, wake) = &*self.shared.initial;
        let done = done
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (done, _) = wake
            .wait_timeout_while(done, timeout, |done| !*done)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *done
    }

    pub fn shutdown(&self, timeout: Duration) -> bool {
        self.shared.stop();
        let started = Instant::now();
        let exited = self
            .shared
            .exited
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if exited.recv_timeout(timeout.saturating_sub(started.elapsed()))
            == Err(RecvTimeoutError::Timeout)
        {
            return false;
        }
        let join = self
            .shared
            .join
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        join.is_none_or(|thread| thread.join().is_ok())
    }
}

struct CleanerLoopContext<'a> {
    last_report: &'a Mutex<SweepReport>,
    initial: &'a (Mutex<bool>, Condvar),
    stopping: &'a AtomicBool,
    metrics: &'a LogMetrics,
}

fn cleaner_loop(
    receiver: Receiver<()>,
    root: &Path,
    policy: &RetentionPolicy,
    active: &ActiveFiles,
    context: CleanerLoopContext<'_>,
) {
    let mut cursor = SweepCursor::default();
    sweep(
        root,
        policy,
        active,
        context.last_report,
        &mut cursor,
        context.metrics,
    );
    {
        let (done, wake) = context.initial;
        *done
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        wake.notify_all();
    }
    while !context.stopping.load(Ordering::Acquire) {
        if receiver.recv_timeout(policy.sweep_interval) == Err(RecvTimeoutError::Disconnected)
            || context.stopping.load(Ordering::Acquire)
        {
            return;
        }
        sweep(
            root,
            policy,
            active,
            context.last_report,
            &mut cursor,
            context.metrics,
        );
    }
}

fn sweep(
    root: &Path,
    policy: &RetentionPolicy,
    active: &ActiveFiles,
    last_report: &Mutex<SweepReport>,
    cursor: &mut SweepCursor,
    metrics: &LogMetrics,
) {
    let report = sweep_root_with_cursor(root, policy, SystemTime::now(), active, cursor);
    metrics.record_sweep(&report);
    *last_report
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = report;
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/observability/src/cleanup/cleaner.rs"]
mod tests;
