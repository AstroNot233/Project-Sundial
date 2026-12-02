// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::time::Duration;

#[cfg(target_os = "linux")]
use std::time::Instant;

use super::test_support::{files_under, utc_plus_eight, with_sink, with_sink_and_metrics, zoned};
use super::*;
use crate::{Metrics, Secret, metric, redact_url};
use tracing_subscriber::layer::SubscriberExt as _;

#[test]
fn file_sink_publishes_record_and_cleanup_metrics() {
    let root = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(zoned(
        "2026-12-01T08:00:00Z",
        utc_plus_eight(),
    )));
    let (_, report, metrics) = with_sink_and_metrics(
        FileSinkConfig::main(root.path()),
        clock,
        |_| tracing::info!(target: "axlauncher_core::metrics", "measured"),
    );
    assert!(report.writer_joined);
    assert!(report.cleaner_joined);

    let snapshot = metrics.snapshot();
    assert_eq!(snapshot.counters.get(metric::LOG_RECORDS_WRITTEN), Some(&1));
    assert_eq!(snapshot.counters.get(metric::LOG_FLUSH_FAILURES), Some(&0));
    assert_eq!(
        snapshot.counters.get(metric::LOG_SHUTDOWN_TIMEOUTS),
        Some(&0)
    );
    assert!(
        snapshot
            .counters
            .get(metric::LOG_CLEANUP_SWEEPS)
            .is_some_and(|sweeps| *sweeps >= 1)
    );
}

#[test]
fn panic_and_shutdown_flush_failures_increment_metrics() {
    let root = tempfile::tempdir().unwrap();
    let metrics = Metrics::default();
    let clock = Arc::new(ManualClock::new(zoned(
        "2026-12-01T08:00:00Z",
        utc_plus_eight(),
    )));
    let (_, handle) =
        layer_with_metrics(FileSinkConfig::main(root.path()), clock, metrics.clone()).unwrap();
    let report = handle.shutdown(Duration::from_secs(5));
    assert!(!report.timed_out);
    assert!(handle.flush_after_panic(Duration::ZERO));
    assert_eq!(
        metrics.snapshot().counters.get(metric::LOG_FLUSH_FAILURES),
        Some(&0)
    );

    let blocked = root.path().join("blocked");
    std::fs::write(&blocked, b"not a directory").unwrap();
    let metrics = Metrics::default();
    let clock = Arc::new(ManualClock::new(zoned(
        "2026-12-01T08:00:00Z",
        utc_plus_eight(),
    )));
    let mut config = FileSinkConfig::main(&blocked);
    config.retention.max_age = None;
    let (layer, handle) = layer_with_metrics(config, clock, metrics.clone()).unwrap();
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(target: "axlauncher_core::flush_metric", "cannot be written");
    });
    assert!(!handle.flush_after_panic(Duration::from_secs(2)));
    assert_eq!(
        metrics.snapshot().counters.get(metric::LOG_FLUSH_FAILURES),
        Some(&1)
    );

    let metrics = Metrics::default();
    let clock = Arc::new(ManualClock::new(zoned(
        "2026-12-01T08:00:00Z",
        utc_plus_eight(),
    )));
    let mut config = FileSinkConfig::main(&blocked);
    config.retention.max_age = None;
    let (layer, handle) = layer_with_metrics(config, clock, metrics.clone()).unwrap();
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(target: "axlauncher_core::flush_metric", "shutdown cannot be written");
    });
    let report = handle.shutdown(Duration::from_secs(5));
    assert!(!report.timed_out);
    assert_eq!(report.stats.dropped_io, 1);
    assert_eq!(
        metrics.snapshot().counters.get(metric::LOG_FLUSH_FAILURES),
        Some(&1)
    );
}

#[test]
fn file_sink_redacts_secrets_and_url_details_end_to_end() {
    let root = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(zoned(
        "2026-12-01T08:00:00Z",
        utc_plus_eight(),
    )));
    let secret = "file-sink-secret-value";
    let url = "https://user:password@example.com/private?api_key=query";
    with_sink(FileSinkConfig::main(root.path()), clock, |_| {
        tracing::info!(
            target: "axlauncher_core::redaction",
            secret = %Secret::new(secret),
            url = %redact_url(url),
            "redaction fixture"
        );
    });

    let files = files_under(root.path());
    assert_eq!(files.len(), 1);
    let text = std::fs::read_to_string(root.path().join(&files[0])).unwrap();
    assert!(text.contains("[REDACTED]"));
    assert!(text.contains("https://example.com"));
    assert!(!text.contains(secret));
    assert!(!text.contains("password"));
    assert!(!text.contains("private"));
    assert!(!text.contains("query"));
}

#[test]
fn install_shutdown_cycles_join_every_logging_thread() {
    let baseline = sink_thread_count();
    for _ in 0..8 {
        let root = tempfile::tempdir().unwrap();
        let clock = Arc::new(ManualClock::new(zoned(
            "2026-12-01T08:00:00Z",
            utc_plus_eight(),
        )));
        let (_, report) = with_sink(FileSinkConfig::main(root.path()), clock, |_| {
            tracing::info!(target: "axlauncher_core::cycles", "cycle");
        });
        assert!(!report.timed_out);
        assert!(report.writer_joined);
        assert!(report.cleaner_joined);
        assert_eq!(report.stats.written_records, 1);
    }
    wait_for_threads(baseline);
    assert_eq!(sink_thread_count(), baseline);
}

#[cfg(target_os = "linux")]
fn sink_thread_count() -> usize {
    let Ok(entries) = std::fs::read_dir("/proc/self/task") else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| std::fs::read_to_string(entry.path().join("comm")).ok())
        .filter(|name| name.starts_with("axlauncher-log"))
        .count()
}

#[cfg(not(target_os = "linux"))]
fn sink_thread_count() -> usize {
    0
}

#[cfg(target_os = "linux")]
fn wait_for_threads(baseline: usize) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while sink_thread_count() != baseline && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(not(target_os = "linux"))]
fn wait_for_threads(_baseline: usize) {}
