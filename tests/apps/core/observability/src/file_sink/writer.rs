// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::layer::SubscriberExt as _;

use super::super::test_support::{files_under, lines, read_file, utc_plus_eight, with_sink, zoned};
use super::super::*;
use crate::{LogFormat, Secret, redact, redact_url};

fn main_clock(instant: &str) -> Arc<ManualClock> {
    Arc::new(ManualClock::new(zoned(instant, utc_plus_eight())))
}

fn write_round(round: usize) {
    for index in 0..100 {
        tracing::info!("round {round} record {index}");
    }
}

#[test]
fn local_midnight_rollover_writes_two_flat_daily_files() {
    let root = tempfile::tempdir().unwrap();
    let clock = main_clock("2026-12-01T23:59:59+08:00");
    let setter = Arc::clone(&clock);
    let (handle, report) = with_sink(FileSinkConfig::main(root.path()), clock, move |_| {
        tracing::info!(target: "axlauncher_core::boot", "before midnight");
        setter.set(zoned("2026-12-02T00:00:01+08:00", utc_plus_eight()));
        tracing::info!(target: "axlauncher_core::boot", "after midnight");
    });

    assert!(!report.timed_out);
    assert_eq!(handle.stats().written_records, 2);
    assert_eq!(
        files_under(root.path()),
        vec!["app/main-2026-12-01.log", "app/main-2026-12-02.log",]
    );
    assert_eq!(
        lines(&read_file(root.path(), "app/main-2026-12-01.log")).len(),
        1
    );
    assert_eq!(
        lines(&read_file(root.path(), "app/main-2026-12-02.log")).len(),
        1
    );
}

#[test]
fn a_cross_day_restart_appends_without_truncating_the_prior_file() {
    let root = tempfile::tempdir().unwrap();
    let first_clock = main_clock("2026-11-30T23:00:00+08:00");
    let (_, first) = with_sink(FileSinkConfig::main(root.path()), first_clock, |_| {
        tracing::info!(target: "axlauncher_core::boot", "first day");
    });
    assert!(!first.timed_out);

    let second_clock = main_clock("2026-12-01T01:00:00+08:00");
    let (_, second) = with_sink(FileSinkConfig::main(root.path()), second_clock, |_| {
        tracing::info!(target: "axlauncher_core::boot", "second day");
    });
    assert!(!second.timed_out);

    let first_day = read_file(root.path(), "app/main-2026-11-30.log");
    let second_day = read_file(root.path(), "app/main-2026-12-01.log");
    assert!(first_day.contains("first day"));
    assert!(!first_day.contains("second day"));
    assert!(second_day.contains("second day"));
}

#[test]
fn a_utc_clock_slices_at_utc_midnight() {
    let root = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(zoned(
        "2026-11-30T15:59:00Z",
        TimeZone::UTC,
    )));
    let setter = Arc::clone(&clock);
    let (_, report) = with_sink(FileSinkConfig::main(root.path()), clock, move |_| {
        tracing::info!(target: "axlauncher_core::boot", "utc before");
        setter.set(zoned("2026-11-30T16:01:00Z", TimeZone::UTC));
        tracing::info!(target: "axlauncher_core::boot", "utc after");
    });
    assert!(!report.timed_out);
    assert_eq!(files_under(root.path()), vec!["app/main-2026-11-30.log"]);
    assert_eq!(
        lines(&read_file(root.path(), "app/main-2026-11-30.log")).len(),
        2
    );
}

#[test]
fn an_unavailable_time_zone_falls_back_to_utc() {
    let time_zone = time_zone_or_utc(TimeZone::get("not/a-real-zone"));
    assert_eq!(time_zone, TimeZone::UTC);
    let now = SystemClock::default().now();
    assert!(now.timestamp().as_nanosecond() > 0);
}

#[test]
fn json_records_include_process_identity_module_and_fields() {
    let root = tempfile::tempdir().unwrap();
    let mut config = FileSinkConfig::main(root.path());
    config.format = LogFormat::Json;
    let (_, report) = with_sink(config, main_clock("2026-12-01T08:00:00+08:00"), |_| {
        tracing::info!(
            target: "axlauncher_network::client",
            status = 200,
            "fetch finished"
        );
    });
    assert!(!report.timed_out);

    let text = read_file(root.path(), "network/main-2026-12-01.log");
    let value: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
    assert_eq!(value["level"], "INFO");
    assert_eq!(value["target"], "axlauncher_network::client");
    assert_eq!(value["module"], "network");
    assert_eq!(value["process"], "main");
    assert_eq!(value["pid"].as_u64(), Some(u64::from(std::process::id())));
    assert_eq!(value["message"], "fetch finished");
    assert_eq!(value["fields"]["status"], "200");
}

#[test]
fn text_records_are_ansi_free_and_order_fields_deterministically() {
    let root = tempfile::tempdir().unwrap();
    let (_, report) = with_sink(
        FileSinkConfig::main(root.path()),
        main_clock("2026-12-01T08:00:00+08:00"),
        |_| {
            tracing::info!(zebra = 2, alpha = 1, "ordered");
        },
    );
    assert!(!report.timed_out);
    let text = files_under(root.path())
        .first()
        .map(|file| read_file(root.path(), file))
        .unwrap();
    assert!(!text.contains('\u{1b}'));
    assert!(text.contains("INFO"));
    assert!(text.contains("app main: ordered alpha=1 zebra=2"));
}

#[test]
fn secrets_and_signed_urls_stay_redacted_in_file_output() {
    let root = tempfile::tempdir().unwrap();
    let (_, report) = with_sink(
        FileSinkConfig::main(root.path()),
        main_clock("2026-12-01T08:00:00+08:00"),
        |_| {
            tracing::info!(
                secret = %Secret::new("plaintext-token"),
                borrowed = %redact("other-plaintext"),
                url = %redact_url(
                    "https://user:url-secret@example.com:8443/private?token=query#fragment"
                ),
                "login"
            );
        },
    );
    assert!(!report.timed_out);
    let text = read_file(root.path(), "app/main-2026-12-01.log");
    assert!(text.contains("[REDACTED]"));
    assert!(text.contains("https://example.com:8443"));
    for forbidden in [
        "plaintext-token",
        "other-plaintext",
        "url-secret",
        "private",
        "query",
        "fragment",
    ] {
        assert!(!text.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn shutdown_flushes_every_queued_record_and_repeats_cleanly() {
    for round in 0..10 {
        let root = tempfile::tempdir().unwrap();
        let (handle, report) = with_sink(
            FileSinkConfig::main(root.path()),
            main_clock("2026-12-01T08:00:00+08:00"),
            |_| write_round(round),
        );
        assert!(!report.timed_out, "round {round}");
        assert!(report.writer_joined && report.cleaner_joined);
        assert_eq!(handle.stats().written_records, 100);
        let text = read_file(root.path(), "app/main-2026-12-01.log");
        assert_eq!(lines(&text).len(), 100);
        root.close().unwrap();
    }
}

#[test]
fn a_full_queue_drops_without_blocking_or_panicking() {
    let root = tempfile::tempdir().unwrap();
    let mut config = FileSinkConfig::main(root.path());
    config.queue_capacity = 1;
    let (handle, report) = with_sink(config, main_clock("2026-12-01T08:00:00+08:00"), |_| {
        for index in 0..100_000 {
            tracing::info!("queued record {index}");
        }
    });
    assert!(!report.timed_out);
    assert!(handle.stats().dropped_queue_full > 0);
}

#[test]
fn an_unwritable_root_degrades_without_panicking() {
    let root = tempfile::tempdir().unwrap();
    let blocked = root.path().join("log-root");
    std::fs::write(&blocked, b"not a directory").unwrap();
    let mut config = FileSinkConfig::main(&blocked);
    config.retention.max_age = None;
    let (handle, report) = with_sink(config, main_clock("2026-12-01T08:00:00+08:00"), |_| {
        tracing::info!(target: "axlauncher_core::boot", "cannot be written");
        tracing::info!(target: "axlauncher_core::boot", "also cannot be written");
    });
    assert!(!report.timed_out);
    assert_eq!(handle.stats().written_records, 0);
    assert!(handle.stats().dropped_io >= 1);
    assert!(blocked.is_file());
}

#[test]
fn repeated_identical_events_are_summarized_instead_of_flooding_disk() {
    let root = tempfile::tempdir().unwrap();
    let mut config = FileSinkConfig::main(root.path());
    config.queue_capacity = 32_768;
    let (handle, report) = with_sink(config, main_clock("2026-12-01T08:00:00+08:00"), |_| {
        for _ in 0..20_000 {
            tracing::info!(target: "axlauncher_event::dispatch", "repeated event");
        }
    });
    assert!(!report.timed_out);
    assert!(handle.stats().throttled_records > 0);
    assert!(handle.stats().written_records <= 2);
    let text = read_file(root.path(), "event/main-2026-12-01.log");
    let lines = lines(&text);
    assert!(lines.len() <= 2, "{} lines", lines.len());
    assert!(lines.iter().any(|line| line.contains("suppressed")));
}

#[test]
fn the_file_level_can_change_at_runtime() {
    let root = tempfile::tempdir().unwrap();
    let (_, report) = with_sink(
        FileSinkConfig::main(root.path()),
        main_clock("2026-12-01T08:00:00+08:00"),
        |handle| {
            tracing::info!(target: "axlauncher_core::boot", "visible info");
            handle.set_file_level(LevelFilter::WARN);
            tracing::info!(target: "axlauncher_core::boot", "hidden info");
            tracing::warn!(target: "axlauncher_core::boot", "visible warn");
        },
    );
    assert!(!report.timed_out);
    let text = read_file(root.path(), "app/main-2026-12-01.log");
    assert!(text.contains("visible info"));
    assert!(!text.contains("hidden info"));
    assert!(text.contains("visible warn"));
}

#[test]
fn shutdown_waits_for_the_writer_before_the_timeout() {
    let root = tempfile::tempdir().unwrap();
    let clock = main_clock("2026-12-01T08:00:00+08:00");
    let (layer, handle) = layer_with_clock(FileSinkConfig::main(root.path()), clock).unwrap();
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!("last record");
    });
    let report = handle.shutdown(Duration::from_secs(5));
    assert!(!report.timed_out);
    assert!(report.writer_joined && report.cleaner_joined);
    assert_eq!(report.stats.written_records, 1);
}

#[cfg(unix)]
#[test]
fn an_existing_symlink_daily_file_is_not_followed() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("outside.log");
    std::fs::write(&outside_file, "outside\n").unwrap();
    let directory = root.path().join("app");
    std::fs::create_dir_all(&directory).unwrap();
    symlink(&outside_file, directory.join("main-2026-12-01.log")).unwrap();

    let (handle, report) = with_sink(
        FileSinkConfig::main(root.path()),
        main_clock("2026-12-01T08:00:00+08:00"),
        |_| {
            tracing::info!(target: "axlauncher_core::boot", "must not escape");
        },
    );

    assert!(!report.timed_out);
    assert_eq!(handle.stats().written_records, 0);
    assert!(handle.stats().dropped_io >= 1);
    assert_eq!(std::fs::read_to_string(outside_file).unwrap(), "outside\n");
}

#[cfg(windows)]
#[test]
fn an_existing_windows_symlink_daily_file_is_not_followed() {
    use std::os::windows::fs::symlink_file;

    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("outside.log");
    std::fs::write(&outside_file, "outside\n").unwrap();
    let directory = root.path().join("app");
    std::fs::create_dir_all(&directory).unwrap();
    if symlink_file(&outside_file, directory.join("main-2026-12-01.log")).is_err() {
        return;
    }

    let (handle, report) = with_sink(
        FileSinkConfig::main(root.path()),
        main_clock("2026-12-01T08:00:00+08:00"),
        |_| {
            tracing::info!(target: "axlauncher_core::boot", "must not escape");
        },
    );

    assert!(!report.timed_out);
    assert_eq!(handle.stats().written_records, 0);
    assert!(handle.stats().dropped_io >= 1);
    assert_eq!(std::fs::read_to_string(outside_file).unwrap(), "outside\n");
}

#[cfg(unix)]
#[test]
fn a_replaced_module_directory_does_not_redirect_the_writer() {
    let root = tempfile::tempdir().unwrap();
    let clock = main_clock("2026-12-01T08:00:00+08:00");
    let (layer, handle) = layer_with_clock(FileSinkConfig::main(root.path()), clock).unwrap();
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(target: "axlauncher_core::boot", "first");
        assert!(handle.flush(Duration::from_secs(2)));
        std::fs::rename(root.path().join("app"), root.path().join("app-old")).unwrap();
        std::fs::create_dir(root.path().join("app")).unwrap();
        tracing::info!(target: "axlauncher_core::boot", "second");
    });
    let report = handle.shutdown(Duration::from_secs(5));

    assert!(!report.timed_out);
    assert!(!root.path().join("app/main-2026-12-01.log").exists());
    let retained = read_file(root.path(), "app-old/main-2026-12-01.log");
    assert!(retained.contains("first"));
    assert!(retained.contains("second"));
}

#[test]
fn nested_spans_keep_ancestor_trace_context() {
    let text_root = tempfile::tempdir().unwrap();
    let (_, text_report) = with_sink(
        FileSinkConfig::main(text_root.path()),
        main_clock("2026-12-01T08:00:00+08:00"),
        |_| {
            let outer = tracing::info_span!(
                "outer",
                trace_id = "trace-1",
                span_id = 10_u64,
                parent_span_id = 1_u64
            );
            let _outer = outer.enter();
            let inner = tracing::info_span!("inner");
            let _inner = inner.enter();
            tracing::info!(target: "axlauncher_core::boot", "nested event");
        },
    );
    assert!(!text_report.timed_out);
    let text = read_file(text_root.path(), "app/main-2026-12-01.log");
    assert!(text.contains("span=inner"));
    assert!(text.contains("trace_id=trace-1"), "{text}");
    assert!(text.contains("span_id=10"));
    assert!(text.contains("parent_span_id=1"));

    let json_root = tempfile::tempdir().unwrap();
    let mut config = FileSinkConfig::main(json_root.path());
    config.format = LogFormat::Json;
    let (_, json_report) = with_sink(config, main_clock("2026-12-01T08:00:00+08:00"), |_| {
        let outer = tracing::info_span!(
            "outer",
            trace_id = "trace-1",
            span_id = 10_u64,
            parent_span_id = 1_u64
        );
        let _outer = outer.enter();
        let inner = tracing::info_span!("inner");
        let _inner = inner.enter();
        tracing::info!(target: "axlauncher_core::boot", "nested event");
    });
    assert!(!json_report.timed_out);
    let text = read_file(json_root.path(), "app/main-2026-12-01.log");
    let value: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
    assert_eq!(value["span"]["name"], "inner");
    assert_eq!(value["trace_id"], "trace-1");
    assert_eq!(value["span_id"], "10");
    assert_eq!(value["parent_span_id"], "1");
}

#[test]
fn control_characters_and_backslashes_are_escaped_in_text_output() {
    let root = tempfile::tempdir().unwrap();
    let message = "esc\u{1b}[31m\u{7}\u{85}\u{2028}\u{2029}\\literal";
    let (_, report) = with_sink(
        FileSinkConfig::main(root.path()),
        main_clock("2026-12-01T08:00:00+08:00"),
        |_| {
            tracing::info!(target: "axlauncher_core::boot", value = message, "{message}");
        },
    );
    assert!(!report.timed_out);
    let text = read_file(root.path(), "app/main-2026-12-01.log");
    for character in text.trim_end_matches('\n').chars() {
        assert!(
            !character.is_control() && !matches!(character, '\u{0085}' | '\u{2028}' | '\u{2029}'),
            "raw control character in {text:?}"
        );
    }
    assert!(text.contains("\\u{001B}"));
    assert!(text.contains("\\\\literal"));
}

#[test]
fn concurrent_shutdowns_share_one_completed_report() {
    let root = tempfile::tempdir().unwrap();
    let (layer, handle) = layer_with_clock(
        FileSinkConfig::main(root.path()),
        main_clock("2026-12-01T08:00:00+08:00"),
    )
    .unwrap();
    drop(layer);
    let second = handle.clone();
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let first_barrier = Arc::clone(&barrier);
    let first = std::thread::spawn(move || {
        first_barrier.wait();
        handle.shutdown(Duration::from_secs(5))
    });
    let second = std::thread::spawn(move || {
        barrier.wait();
        second.shutdown(Duration::from_secs(5))
    });
    let first = first.join().unwrap();
    let second = second.join().unwrap();
    assert!(!first.timed_out);
    assert_eq!(first, second);
    assert!(first.writer_joined && first.cleaner_joined);
}
