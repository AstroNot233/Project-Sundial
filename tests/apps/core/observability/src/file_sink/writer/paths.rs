// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use tracing_subscriber::layer::SubscriberExt as _;

use super::super::super::*;
use super::super::test_support::with_sink;
#[cfg(unix)]
use super::super::test_support::{read_file, utc_plus_eight, zoned};

use super::tests::main_clock;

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
    let (layer, handle) = layer_with_clock(
        FileSinkConfig::main(root.path()),
        main_clock("2026-12-01T08:00:00+08:00"),
    )
    .unwrap();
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

#[cfg(unix)]
#[test]
fn a_removed_module_directory_is_recreated_after_rotation() {
    let root = tempfile::tempdir().unwrap();
    let clock = main_clock("2026-12-01T23:59:00+08:00");
    let setter = std::sync::Arc::clone(&clock);
    let (layer, handle) = layer_with_clock(FileSinkConfig::main(root.path()), clock).unwrap();
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(target: "axlauncher_core::boot", "first day");
        assert!(handle.flush(Duration::from_secs(2)));
        std::fs::remove_dir_all(root.path().join("app")).unwrap();
        setter.set(zoned("2026-12-02T00:01:00+08:00", utc_plus_eight()));
        tracing::info!(target: "axlauncher_core::boot", "second day");
    });
    let report = handle.shutdown(Duration::from_secs(5));

    assert!(!report.timed_out);
    let text = read_file(root.path(), "app/main-2026-12-02.log");
    assert!(text.contains("second day"));
}

#[test]
fn a_hardlinked_daily_file_is_not_appended() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("outside.log");
    std::fs::write(&outside_file, "outside\n").unwrap();
    let directory = root.path().join("app");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::hard_link(&outside_file, directory.join("main-2026-12-01.log")).unwrap();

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

#[test]
fn an_event_captured_during_shutdown_is_rejected_before_enqueueing() {
    let root = tempfile::tempdir().unwrap();
    let clock = main_clock("2026-12-01T08:00:00+08:00");
    let (layer, handle) = layer_with_clock(FileSinkConfig::main(root.path()), clock).unwrap();
    let subscriber = tracing_subscriber::registry().with(layer);
    let (captured, capture_ready) = std::sync::mpsc::sync_channel(1);
    let (resume, continue_writing) = std::sync::mpsc::sync_channel(1);
    let logging = move || {
        let pause = std::fmt::from_fn(|formatter| {
            captured.send(()).unwrap();
            continue_writing
                .recv_timeout(Duration::from_secs(10))
                .unwrap();
            formatter.write_str("captured")
        });
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "axlauncher_core::boot", state = %pause, "during shutdown");
        });
    };
    let report = std::thread::scope(|scope| {
        let logging = scope.spawn(logging);
        capture_ready.recv_timeout(Duration::from_secs(2)).unwrap();
        let report = handle.shutdown(Duration::from_secs(5));
        resume.send(()).unwrap();
        logging.join().unwrap();
        report
    });
    assert!(!report.timed_out);
    assert_eq!(report.stats.written_records, 0);
    assert_eq!(handle.stats().rejected_after_shutdown, 1);
}
