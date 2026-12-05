// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::{Counter, Metrics, metric};

/// Cached metric handles shared by one process's file sink and cleaner.
#[derive(Clone)]
pub(crate) struct LogMetrics {
    written: Counter,
    dropped_queue_full: Counter,
    dropped_io: Counter,
    throttled: Counter,
    rejected_after_shutdown: Counter,
    flush_failures: Counter,
    shutdown_timeouts: Counter,
    pub(super) cleanup: CleanupMetrics,
}

#[derive(Clone)]
pub(super) struct CleanupMetrics {
    pub(super) sweeps: Counter,
    pub(super) scanned: Counter,
    pub(super) deleted: Counter,
    pub(super) bytes_deleted: Counter,
    pub(super) errors: Counter,
    pub(super) skipped_active: Counter,
    pub(super) skipped_locked: Counter,
    pub(super) skipped_symlink: Counter,
    pub(super) skipped_nested: Counter,
    pub(super) skipped_unknown: Counter,
    pub(super) skipped_recent: Counter,
    pub(super) skipped_future: Counter,
    pub(super) skipped_changed: Counter,
    pub(super) root_rejected: Counter,
}

impl LogMetrics {
    pub(crate) fn new(metrics: &Metrics) -> Self {
        Self {
            written: metrics.counter(metric::LOG_RECORDS_WRITTEN),
            dropped_queue_full: metrics.counter(metric::LOG_RECORDS_DROPPED_QUEUE_FULL),
            dropped_io: metrics.counter(metric::LOG_RECORDS_DROPPED_IO),
            throttled: metrics.counter(metric::LOG_RECORDS_THROTTLED),
            rejected_after_shutdown: metrics.counter(metric::LOG_RECORDS_REJECTED_AFTER_SHUTDOWN),
            flush_failures: metrics.counter(metric::LOG_FLUSH_FAILURES),
            shutdown_timeouts: metrics.counter(metric::LOG_SHUTDOWN_TIMEOUTS),
            cleanup: CleanupMetrics::new(metrics),
        }
    }

    pub(crate) fn record_written(&self) {
        self.written.inc();
    }

    pub(crate) fn record_queue_full(&self) {
        self.dropped_queue_full.inc();
    }

    pub(crate) fn record_io_drop(&self) {
        self.dropped_io.inc();
    }

    pub(crate) fn record_throttled(&self) {
        self.throttled.inc();
    }

    pub(crate) fn record_rejected_after_shutdown(&self) {
        self.rejected_after_shutdown.inc();
    }

    pub(crate) fn record_flush_failure(&self) {
        self.flush_failures.inc();
    }

    pub(crate) fn record_shutdown_timeout(&self) {
        self.shutdown_timeouts.inc();
    }
}

impl CleanupMetrics {
    fn new(metrics: &Metrics) -> Self {
        Self {
            sweeps: metrics.counter(metric::LOG_CLEANUP_SWEEPS),
            scanned: metrics.counter(metric::LOG_CLEANUP_SCANNED),
            deleted: metrics.counter(metric::LOG_CLEANUP_DELETED),
            bytes_deleted: metrics.counter(metric::LOG_CLEANUP_BYTES_DELETED),
            errors: metrics.counter(metric::LOG_CLEANUP_ERRORS),
            skipped_active: metrics.counter(metric::LOG_CLEANUP_SKIPPED_ACTIVE),
            skipped_locked: metrics.counter(metric::LOG_CLEANUP_SKIPPED_LOCKED),
            skipped_symlink: metrics.counter(metric::LOG_CLEANUP_SKIPPED_SYMLINK),
            skipped_nested: metrics.counter(metric::LOG_CLEANUP_SKIPPED_NESTED),
            skipped_unknown: metrics.counter(metric::LOG_CLEANUP_SKIPPED_UNKNOWN),
            skipped_recent: metrics.counter(metric::LOG_CLEANUP_SKIPPED_RECENT),
            skipped_future: metrics.counter(metric::LOG_CLEANUP_SKIPPED_FUTURE),
            skipped_changed: metrics.counter(metric::LOG_CLEANUP_SKIPPED_CHANGED),
            root_rejected: metrics.counter(metric::LOG_CLEANUP_ROOT_REJECTED),
        }
    }
}
