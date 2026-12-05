// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tracing::level_filters::LevelFilter;

use super::counters::SinkCounters;
use super::layer::encode_level;
use super::writer::{WriterCommand, WriterSender};
use crate::cleanup::{CleanerHandle, LogMetrics};

/// The default wait for a file flush.
pub const DEFAULT_FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

/// The default wait for the writer and cleaner threads at shutdown.
pub const DEFAULT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Counters for records accepted, dropped and throttled by one file sink.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SinkStats {
    pub written_records: u64,
    pub dropped_queue_full: u64,
    pub dropped_io: u64,
    pub throttled_records: u64,
    pub rejected_after_shutdown: u64,
}

/// The terminal state of one file sink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShutdownReport {
    pub stats: SinkStats,
    pub timed_out: bool,
    pub writer_joined: bool,
    pub cleaner_joined: bool,
}

pub(super) struct HandleParts {
    pub sender: WriterSender,
    pub writer: JoinHandle<()>,
    pub cleaner: CleanerHandle,
    pub counters: Arc<SinkCounters>,
    pub level: Arc<AtomicU8>,
    pub metrics: LogMetrics,
}

struct SinkShared {
    sender: WriterSender,
    writer: Mutex<Option<JoinHandle<()>>>,
    cleaner: Mutex<Option<CleanerHandle>>,
    counters: Arc<SinkCounters>,
    level: Arc<AtomicU8>,
    metrics: LogMetrics,
    shutdown: Mutex<ShutdownState>,
    shutdown_complete: Condvar,
}

#[derive(Default)]
struct ShutdownState {
    report: Option<ShutdownReport>,
    running: bool,
}

enum PanicFlush {
    Flushed,
    AlreadyShutDown,
    Failed,
}

/// The process-side control for one file sink.
#[derive(Clone)]
pub struct FileSinkHandle {
    shared: Arc<SinkShared>,
}

impl FileSinkHandle {
    pub(super) fn new(parts: HandleParts) -> Self {
        Self {
            shared: Arc::new(SinkShared {
                sender: parts.sender,
                writer: Mutex::new(Some(parts.writer)),
                cleaner: Mutex::new(Some(parts.cleaner)),
                counters: parts.counters,
                level: parts.level,
                metrics: parts.metrics,
                shutdown: Mutex::new(ShutdownState::default()),
                shutdown_complete: Condvar::new(),
            }),
        }
    }

    pub fn set_file_level(&self, level: LevelFilter) {
        self.shared
            .level
            .store(encode_level(level), Ordering::Relaxed);
    }

    pub fn stats(&self) -> SinkStats {
        stats(&self.shared.counters)
    }

    /// Flushes the queue through this call's position.
    ///
    /// A timeout or an I/O failure since the preceding completed flush yields `false`.
    pub fn flush(&self, timeout: Duration) -> bool {
        let success = self.shared.flush(timeout);
        if !success {
            self.shared.metrics.record_flush_failure();
        }
        success
    }

    /// Best-effort flush for a panic hook. It never waits for a held lock.
    pub(crate) fn flush_after_panic(&self, timeout: Duration) -> bool {
        self.shared.flush_after_panic(timeout)
    }

    /// Stops both threads. Repeated calls return the first report unchanged.
    pub fn shutdown(&self, timeout: Duration) -> ShutdownReport {
        self.shared.shutdown(timeout)
    }
}

impl SinkShared {
    fn flush(&self, timeout: Duration) -> bool {
        if self
            .shutdown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .report
            .is_some()
        {
            return false;
        }
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let Some(sender) = sender else {
            return false;
        };
        let deadline = Instant::now() + timeout;
        let (reply, reply_rx) = mpsc::sync_channel(1);
        if !send_until(&sender, WriterCommand::Flush(reply), deadline) {
            return false;
        }
        reply_rx.recv_timeout(remaining(deadline)).unwrap_or(false)
    }

    fn shutdown(&self, timeout: Duration) -> ShutdownReport {
        let mut state = self
            .shutdown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(report) = &state.report {
            return report.clone();
        }
        if state.running {
            let (state, _) = self
                .shutdown_complete
                .wait_timeout_while(state, timeout, |state| state.report.is_none())
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            return state
                .report
                .clone()
                .unwrap_or_else(|| self.timed_out_shutdown_report());
        }
        state.running = true;
        drop(state);
        let report = self.perform_shutdown(timeout);
        let mut state = self
            .shutdown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.report = Some(report.clone());
        state.running = false;
        self.shutdown_complete.notify_all();
        report
    }

    fn perform_shutdown(&self, timeout: Duration) -> ShutdownReport {
        let deadline = Instant::now() + timeout;
        let mut timed_out = false;
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let writer_joined = self.stop_writer(sender, deadline, &mut timed_out);
        let cleaner = self
            .cleaner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let cleaner_joined = stop_cleaner(cleaner, deadline, &mut timed_out);
        let report = ShutdownReport {
            stats: stats(&self.counters),
            timed_out,
            writer_joined,
            cleaner_joined,
        };
        if report.timed_out {
            self.metrics.record_shutdown_timeout();
        }
        report
    }

    fn timed_out_shutdown_report(&self) -> ShutdownReport {
        self.metrics.record_shutdown_timeout();
        ShutdownReport {
            stats: stats(&self.counters),
            timed_out: true,
            writer_joined: false,
            cleaner_joined: false,
        }
    }

    fn flush_after_panic(&self, timeout: Duration) -> bool {
        match self.try_flush_after_panic(timeout) {
            PanicFlush::Flushed | PanicFlush::AlreadyShutDown => true,
            PanicFlush::Failed => {
                self.metrics.record_flush_failure();
                false
            }
        }
    }

    fn try_flush_after_panic(&self, timeout: Duration) -> PanicFlush {
        let Ok(shutdown) = self.shutdown.try_lock() else {
            return PanicFlush::Failed;
        };
        if shutdown.report.is_some() {
            return PanicFlush::AlreadyShutDown;
        }
        drop(shutdown);
        let Ok(sender_guard) = self.sender.try_lock() else {
            return PanicFlush::Failed;
        };
        let Some(sender) = sender_guard.clone() else {
            return self.panic_flush_without_sender();
        };
        drop(sender_guard);
        let deadline = Instant::now() + timeout;
        let (reply, reply_rx) = mpsc::sync_channel(1);
        if !send_until(&sender, WriterCommand::Flush(reply), deadline) {
            return PanicFlush::Failed;
        }
        match reply_rx.recv_timeout(remaining(deadline)) {
            Ok(true) => PanicFlush::Flushed,
            Ok(false) | Err(_) => PanicFlush::Failed,
        }
    }

    fn panic_flush_without_sender(&self) -> PanicFlush {
        if self
            .shutdown
            .try_lock()
            .is_ok_and(|state| state.report.is_some())
        {
            PanicFlush::AlreadyShutDown
        } else {
            PanicFlush::Failed
        }
    }

    fn join_writer(&self, acknowledged: bool) -> bool {
        let writer = self
            .writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        match writer {
            Some(writer) if acknowledged => writer.join().is_ok(),
            Some(writer) => {
                drop(writer);
                false
            }
            None => true,
        }
    }

    fn stop_writer(
        &self,
        sender: Option<SyncSender<WriterCommand>>,
        deadline: Instant,
        timed_out: &mut bool,
    ) -> bool {
        let Some(sender) = sender else {
            return true;
        };
        let (reply, reply_rx) = mpsc::sync_channel(1);
        let sent = send_until(&sender, WriterCommand::Shutdown(reply), deadline);
        let acknowledged = sent && reply_rx.recv_timeout(remaining(deadline)).is_ok();
        if !acknowledged {
            *timed_out = true;
        }
        self.join_writer(acknowledged)
    }
}

impl Drop for SinkShared {
    fn drop(&mut self) {
        self.shutdown(DEFAULT_SHUTDOWN_TIMEOUT);
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/observability/src/file_sink/handle.rs"]
mod tests;

fn send_until(
    sender: &SyncSender<WriterCommand>,
    mut command: WriterCommand,
    deadline: Instant,
) -> bool {
    loop {
        match sender.try_send(command) {
            Ok(()) => return true,
            Err(TrySendError::Full(_)) if Instant::now() >= deadline => return false,
            Err(TrySendError::Full(returned)) => {
                command = returned;
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(TrySendError::Disconnected(_)) => return false,
        }
    }
}

fn stop_cleaner(cleaner: Option<CleanerHandle>, deadline: Instant, timed_out: &mut bool) -> bool {
    let Some(cleaner) = cleaner else {
        return true;
    };
    let joined = cleaner.shutdown(remaining(deadline));
    if !joined {
        *timed_out = true;
    }
    joined
}

fn remaining(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

fn stats(counters: &SinkCounters) -> SinkStats {
    SinkStats {
        written_records: counters.written.load(Ordering::Relaxed),
        dropped_queue_full: counters.dropped_queue_full.load(Ordering::Relaxed),
        dropped_io: counters.dropped_io.load(Ordering::Relaxed),
        throttled_records: counters.throttled.load(Ordering::Relaxed),
        rejected_after_shutdown: counters.rejected_after_shutdown.load(Ordering::Relaxed),
    }
}
