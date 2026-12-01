// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::super::test_support::{minutes_ago, plant};
use super::*;
use crate::Metrics;

fn policy(sweep_interval: Duration) -> RetentionPolicy {
    RetentionPolicy {
        max_age: Some(Duration::ZERO),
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
        LogMetrics::new(&Metrics::default()),
    )
    .unwrap();

    assert!(cleaner.wait_for_initial_sweep(Duration::from_secs(2)));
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
        LogMetrics::new(&Metrics::default()),
    )
    .unwrap();
    assert!(cleaner.wait_for_initial_sweep(Duration::from_secs(2)));
    let expired = plant(
        root.path(),
        "storage",
        "main-2020-01-01.log",
        minutes_ago(now, 60),
        1,
    );

    cleaner.trigger().trigger_sweep();

    assert!(wait_for(|| cleaner.last_report().deleted >= 1));
    assert!(cleaner.last_report().deleted >= 1);
    assert!(!expired.exists());
    assert!(cleaner.shutdown(Duration::from_secs(2)));
}

#[test]
fn pending_triggers_coalesce_and_shutdown_skips_the_pending_sweep() {
    let root = tempfile::tempdir().unwrap();
    plant(
        root.path(),
        "app",
        "main-2020-01-01.log",
        minutes_ago(SystemTime::now(), 60),
        1,
    );
    let (wake, receiver) = mpsc::sync_channel(1);
    let trigger = CleanerTrigger { wake };
    for _ in 0..100 {
        trigger.trigger_sweep();
    }
    assert_eq!(receiver.try_recv(), Ok(()));
    assert_eq!(receiver.try_recv(), Err(mpsc::TryRecvError::Empty));
    trigger.trigger_sweep();

    let report = Mutex::new(SweepReport::default());
    cleaner_loop(
        receiver,
        root.path(),
        &policy(Duration::from_secs(60)),
        &ActiveFiles::new(),
        CleanerLoopContext {
            last_report: &report,
            initial: &(Mutex::new(false), Condvar::new()),
            stopping: &AtomicBool::new(true),
            metrics: &LogMetrics::new(&Metrics::default()),
        },
    );
    assert_eq!(report.into_inner().unwrap().deleted, 1);
}

#[test]
fn shutdown_is_deterministic_and_idempotent() {
    let root = tempfile::tempdir().unwrap();
    let active = Arc::new(ActiveFiles::new());
    let cleaner = CleanerHandle::start(
        root.path().to_path_buf(),
        policy(Duration::from_secs(60)),
        Arc::clone(&active),
        LogMetrics::new(&Metrics::default()),
    )
    .unwrap();

    assert!(cleaner.shutdown(Duration::from_secs(2)));
    assert!(cleaner.shutdown(Duration::from_secs(2)));
}
