// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::test_support::{files_under, path, utc_plus_eight, with_sink, zoned};
use super::*;
use crate::{
    DEFAULT_MAX_ENTRIES_PER_DIR, DEFAULT_RECENT_MTIME_GUARD, DEFAULT_RETENTION_DAYS,
    DEFAULT_SWEEP_INTERVAL, LogConfig, LogOutput, RetentionPolicy,
};

#[test]
fn writer_thread_marker_is_thread_local() {
    assert!(!on_writer_thread());
    std::thread::spawn(|| {
        assert!(!on_writer_thread());
        mark_writer_thread();
        assert!(on_writer_thread());
    })
    .join()
    .unwrap();
    assert!(!on_writer_thread());
}

#[test]
fn routing_covers_every_known_module_and_falls_back_to_app() {
    assert_eq!(crate::known_log_module("content"), Some("content"));
    assert_eq!(crate::known_log_module("unknown"), None);
    assert!(KNOWN_LOG_MODULES.contains(&"app"));
    assert_eq!(route_module("axlauncher_core::boot"), "app");
    assert_eq!(route_module("axlauncher_host::run"), "app");
    assert_eq!(route_module("axlauncher_network::client"), "network");
    assert_eq!(route_module("axlauncher_storage::commit"), "storage");
    assert_eq!(route_module("axlauncher_state::settings"), "storage");
    assert_eq!(route_module("axlauncher_ui::panel"), "ui");
    assert_eq!(route_module("axlauncher_frontend::run"), "ui");
    assert_eq!(
        route_module("axlauncher_download_engine::queue"),
        "downloads"
    );
    assert_eq!(route_module("axlauncher_install_runtime::game"), "install");
    assert_eq!(route_module("axlauncher_java_discovery::scan"), "java");
    assert_eq!(
        route_module("axlauncher_instance_settings::heap"),
        "settings"
    );
    assert_eq!(route_module("axlauncher_content_index::index"), "content");
    assert_eq!(
        route_module("axlauncher_instance_content::identify"),
        "content"
    );
    assert_eq!(route_module("axlauncher_modrinth::lookup"), "content");
    assert_eq!(route_module("axlauncher_worker::ipc"), "worker");
    assert_eq!(route_module("axlauncher_scheduler::frontend"), "event");
    assert_eq!(
        route_module("axlauncher_scheduler_backend::pipeline"),
        "event"
    );
    assert_eq!(route_module("hyper::proto"), "app");
    assert_eq!(route_module(""), "app");
    for module in KNOWN_LOG_MODULES {
        assert_eq!(route_module(module), *module);
    }
}

#[test]
fn by_target_routing_creates_only_the_modules_that_receive_events() {
    let root = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(zoned(
        "2026-12-01T08:00:00Z",
        utc_plus_eight(),
    )));
    let config = FileSinkConfig::main(root.path());
    let (handle, report) = with_sink(config, clock, |_| {
        tracing::info!(target: "axlauncher_core::boot", "boot");
        tracing::info!(target: "axlauncher_network::client", "fetch");
        tracing::info!(target: "axlauncher_storage::commit", "write");
    });

    assert!(!report.timed_out);
    assert_eq!(handle.stats().written_records, 3);
    assert_eq!(
        files_under(root.path()),
        vec![
            "app/main-2026-12-01.log",
            "network/main-2026-12-01.log",
            "storage/main-2026-12-01.log",
        ]
    );
    assert!(!path(root.path(), "java").exists());
}

#[test]
fn fixed_worker_routing_uses_the_worker_prefix_without_touching_main_files() {
    let root = tempfile::tempdir().unwrap();
    let main_clock = Arc::new(ManualClock::new(zoned(
        "2026-12-01T08:00:00Z",
        utc_plus_eight(),
    )));
    let worker_clock = Arc::new(ManualClock::new(zoned(
        "2026-12-01T08:00:00Z",
        utc_plus_eight(),
    )));
    let (_, main_report) = with_sink(FileSinkConfig::main(root.path()), main_clock, |_| {
        tracing::info!(target: "axlauncher_core::boot", "desktop");
    });
    let (worker, worker_report) = with_sink(
        FileSinkConfig::worker(root.path(), "downloads", "downloads"),
        worker_clock,
        |_| {
            tracing::info!(target: "axlauncher_download_engine::queue", "transfer");
        },
    );

    assert!(!main_report.timed_out);
    assert!(!worker_report.timed_out);
    assert_eq!(worker.stats().written_records, 1);
    assert_eq!(
        files_under(root.path()),
        vec![
            "app/main-2026-12-01.log",
            "downloads/worker-downloads-2026-12-01.log",
        ]
    );
}

#[test]
fn an_unused_sink_creates_no_files_or_directories() {
    let root = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(zoned(
        "2026-12-01T08:00:00Z",
        utc_plus_eight(),
    )));
    let (_, report) = with_sink(FileSinkConfig::main(root.path()), clock, |_| {});
    assert!(!report.timed_out);
    assert!(files_under(root.path()).is_empty());
    assert!(!root.path().exists() || std::fs::read_dir(root.path()).unwrap().next().is_none());
}

#[test]
fn invalid_configuration_is_rejected_before_threads_start() {
    let root = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(zoned(
        "2026-12-01T08:00:00Z",
        utc_plus_eight(),
    )));
    let mut unknown_module = FileSinkConfig::main(root.path());
    unknown_module.routing = ModuleRouting::Fixed {
        module: "not-a-module",
    };
    assert!(layer_with_clock(unknown_module, clock.clone()).is_err());

    let mut bad_worker = FileSinkConfig::main(root.path());
    bad_worker.process = ProcessKind::Worker {
        kind: "Bad Kind".to_owned(),
    };
    assert!(layer_with_clock(bad_worker, clock.clone()).is_err());

    let mut empty_directory = FileSinkConfig::main(root.path());
    empty_directory.directory = PathBuf::new();
    assert!(layer_with_clock(empty_directory, clock.clone()).is_err());

    let mut empty_queue = FileSinkConfig::main(root.path());
    empty_queue.queue_capacity = 0;
    assert!(layer_with_clock(empty_queue, clock.clone()).is_err());

    let mut fast_sweep = FileSinkConfig::main(root.path());
    fast_sweep.retention.sweep_interval = Duration::from_millis(500);
    assert!(layer_with_clock(fast_sweep, clock.clone()).is_err());

    let mut empty_scan = FileSinkConfig::main(root.path());
    empty_scan.retention.max_entries_per_dir = 0;
    assert!(layer_with_clock(empty_scan, clock).is_err());
}

#[test]
fn default_retention_is_seven_days_and_uses_bounded_scans() {
    let policy = RetentionPolicy::default();
    assert_eq!(policy.max_age, Some(Duration::from_secs(7 * 86_400)));
    assert_eq!(policy.sweep_interval, DEFAULT_SWEEP_INTERVAL);
    assert_eq!(policy.recent_mtime_guard, DEFAULT_RECENT_MTIME_GUARD);
    assert_eq!(policy.max_entries_per_dir, DEFAULT_MAX_ENTRIES_PER_DIR);
    assert_eq!(DEFAULT_RETENTION_DAYS, 7);
}

#[test]
fn default_output_remains_stderr_only() {
    assert_eq!(LogConfig::local().output, LogOutput::Stderr);
    assert_eq!(LogConfig::ci().output, LogOutput::Stderr);
}
