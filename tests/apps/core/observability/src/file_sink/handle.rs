// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::AtomicU8;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::super::counters::SinkCounters;
use super::*;
use crate::{Metrics, metric};

fn shared_with_running_shutdown(metrics: &Metrics) -> SinkShared {
    SinkShared {
        sender: Arc::new(Mutex::new(None)),
        writer: Mutex::new(None),
        cleaner: Mutex::new(None),
        counters: Arc::new(SinkCounters::default()),
        level: Arc::new(AtomicU8::new(0)),
        metrics: LogMetrics::new(metrics),
        shutdown: Mutex::new(ShutdownState {
            report: None,
            running: true,
        }),
        shutdown_complete: Condvar::new(),
    }
}

fn finish_shutdown_state(shared: &SinkShared) {
    shared
        .shutdown
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .running = false;
}

#[test]
fn panic_flush_fails_while_shutdown_has_taken_the_sender_without_a_report() {
    let metrics = Metrics::default();
    let shared = shared_with_running_shutdown(&metrics);
    assert!(!shared.flush_after_panic(Duration::ZERO));
    assert_eq!(
        metrics.snapshot().counters.get(metric::LOG_FLUSH_FAILURES),
        Some(&1)
    );
    finish_shutdown_state(&shared);
}

#[test]
fn waiting_shutdown_counts_its_synthetic_timeout() {
    let metrics = Metrics::default();
    let shared = shared_with_running_shutdown(&metrics);

    let report = shared.shutdown(Duration::ZERO);

    assert!(report.timed_out);
    assert_eq!(
        metrics
            .snapshot()
            .counters
            .get(metric::LOG_SHUTDOWN_TIMEOUTS),
        Some(&1)
    );
    finish_shutdown_state(&shared);
}
