// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::super::test_support::{minutes_ago, plant};
use super::*;

fn policy(sweep_interval: Duration) -> RetentionPolicy {
    RetentionPolicy {
        max_age: Some(Duration::ZERO),
        max_files: None,
        max_bytes: None,
        sweep_interval,
        recent_mtime_guard: Duration::ZERO,
        max_entries_per_dir: 1_000,
    }
}

fn wait_for(mut condition: impl FnMut() -> bool) -> bool {
    for _ in 0..200 {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn startup_performs_one_sweep_before_the_thread_waits() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let expired = plant(
        root.path(),
        "app",
        "main-2020-01-01.log",
        minutes_ago(now, 60),
        1,
    );
    let active = Arc::new(ActiveFiles::new());
    let cleaner = CleanerHandle::start(
        root.path().to_path_buf(),
        policy(Duration::from_secs(60)),
        Arc::clone(&active),
    )
    .unwrap();

    assert_eq!(cleaner.last_report().deleted, 1);
    assert!(!expired.exists());
    assert!(cleaner.shutdown(Duration::from_secs(2)));
}

#[test]
fn an_explicit_trigger_runs_a_sweep_immediately() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let active = Arc::new(ActiveFiles::new());
    let cleaner = CleanerHandle::start(
        root.path().to_path_buf(),
        policy(Duration::from_secs(60)),
        Arc::clone(&active),
    )
    .unwrap();
    let expired = plant(
        root.path(),
        "storage",
        "main-2020-01-01.log",
        minutes_ago(now, 60),
        1,
    );

    cleaner
        .trigger()
        .expect("trigger before shutdown")
        .trigger_sweep();

    assert!(wait_for(|| cleaner.last_report().deleted >= 1));
    assert!(!expired.exists());
    assert!(cleaner.shutdown(Duration::from_secs(2)));
}

#[test]
fn the_periodic_timer_runs_without_an_external_signal() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let active = Arc::new(ActiveFiles::new());
    let cleaner = CleanerHandle::start(
        root.path().to_path_buf(),
        policy(Duration::from_millis(50)),
        Arc::clone(&active),
    )
    .unwrap();
    let expired = plant(
        root.path(),
        "network",
        "main-2020-01-01.log",
        minutes_ago(now, 60),
        1,
    );

    assert!(wait_for(|| !expired.exists()));
    assert!(cleaner.shutdown(Duration::from_secs(2)));
}

#[test]
fn shutdown_is_deterministic_and_idempotent() {
    let root = tempfile::tempdir().unwrap();
    let active = Arc::new(ActiveFiles::new());
    let cleaner = CleanerHandle::start(
        root.path().to_path_buf(),
        policy(Duration::from_secs(60)),
        Arc::clone(&active),
    )
    .unwrap();

    assert!(cleaner.shutdown(Duration::from_secs(2)));
    assert!(cleaner.shutdown(Duration::from_secs(2)));
}
