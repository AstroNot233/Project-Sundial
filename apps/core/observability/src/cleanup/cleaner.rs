// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use super::{ActiveFiles, RetentionPolicy, SweepReport, sweep_root};

enum CleanerCommand {
    Trigger,
    Shutdown(mpsc::SyncSender<()>),
}

struct CleanerShared {
    sender: Mutex<Option<Sender<CleanerCommand>>>,
    join: Mutex<Option<JoinHandle<()>>>,
    last_report: Arc<Mutex<SweepReport>>,
}

/// A dedicated retention thread with startup, periodic and explicit triggers.
#[derive(Clone)]
pub struct CleanerHandle {
    shared: Arc<CleanerShared>,
}

/// A non-blocking trigger handed to the writer for post-rotation sweeps.
#[derive(Clone)]
pub struct CleanerTrigger {
    sender: Sender<CleanerCommand>,
}

impl CleanerTrigger {
    pub fn trigger_sweep(&self) {
        let _ = self.sender.send(CleanerCommand::Trigger);
    }
}

impl CleanerHandle {
    pub(crate) fn start(
        root: PathBuf,
        policy: RetentionPolicy,
        active: Arc<ActiveFiles>,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let last_report = Arc::new(Mutex::new(SweepReport::default()));
        let initial = sweep_root(&root, &policy, SystemTime::now(), &active);
        *last_report
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = initial;
        let thread_report = Arc::clone(&last_report);
        let join = thread::Builder::new()
            .name("axlauncher-log-cleaner".to_owned())
            .spawn(move || cleaner_loop(receiver, &root, &policy, &active, &thread_report))?;
        Ok(Self {
            shared: Arc::new(CleanerShared {
                sender: Mutex::new(Some(sender)),
                join: Mutex::new(Some(join)),
                last_report,
            }),
        })
    }

    pub fn trigger(&self) -> Option<CleanerTrigger> {
        let sender = self
            .shared
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()?;
        Some(CleanerTrigger { sender })
    }

    pub fn last_report(&self) -> SweepReport {
        self.shared
            .last_report
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn shutdown(&self, timeout: Duration) -> bool {
        let sender = self
            .shared
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let Some(sender) = sender else {
            return true;
        };
        let (reply, reply_rx) = mpsc::sync_channel(1);
        if sender.send(CleanerCommand::Shutdown(reply)).is_err() {
            self.join();
            return true;
        }
        let acknowledged = reply_rx.recv_timeout(timeout).is_ok();
        if acknowledged {
            self.join();
        }
        acknowledged
    }

    fn join(&self) {
        let join = self
            .shared
            .join
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(join) = join {
            let _ = join.join();
        }
    }
}

fn cleaner_loop(
    receiver: mpsc::Receiver<CleanerCommand>,
    root: &Path,
    policy: &RetentionPolicy,
    active: &Arc<ActiveFiles>,
    last_report: &Arc<Mutex<SweepReport>>,
) {
    let mut last_sweep = Instant::now();
    loop {
        let wait = policy.sweep_interval.saturating_sub(last_sweep.elapsed());
        match receiver.recv_timeout(wait) {
            Ok(CleanerCommand::Trigger) => {
                sweep(root, policy, active, last_report);
                last_sweep = Instant::now();
            }
            Ok(CleanerCommand::Shutdown(reply)) => {
                let _ = reply.send(());
                return;
            }
            Err(RecvTimeoutError::Timeout) => {
                sweep(root, policy, active, last_report);
                last_sweep = Instant::now();
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn sweep(
    root: &Path,
    policy: &RetentionPolicy,
    active: &Arc<ActiveFiles>,
    last_report: &Arc<Mutex<SweepReport>>,
) {
    let report = sweep_root(root, policy, SystemTime::now(), active);
    *last_report
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = report;
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/observability/src/cleanup/cleaner.rs"]
mod tests;
