// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::{Duration, SystemTime};

use super::super::test_support::{days_ago, minutes_ago, plant, planted_file};
use super::*;

fn policy(max_age: Option<Duration>) -> RetentionPolicy {
    RetentionPolicy {
        max_age,
        max_files: None,
        max_bytes: None,
        sweep_interval: Duration::from_secs(30 * 60),
        recent_mtime_guard: Duration::ZERO,
        max_entries_per_dir: 1_000,
    }
}

#[test]
fn seven_day_age_retention_protects_fresh_and_future_files() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let expired = plant(
        root.path(),
        "app",
        "main-2026-11-01.log",
        days_ago(now, 8),
        4,
    );
    let boundary = plant(
        root.path(),
        "app",
        "main-2026-11-02.log",
        days_ago(now, 7),
        4,
    );
    let fresh = plant(
        root.path(),
        "app",
        "main-2026-11-03.log",
        days_ago(now, 6),
        4,
    );
    let future = plant(
        root.path(),
        "app",
        "main-2026-11-04.log",
        now + Duration::from_secs(3_600),
        4,
    );

    let report = sweep_root(
        root.path(),
        &policy(Some(Duration::from_secs(7 * 86_400))),
        now,
        &ActiveFiles::new(),
    );

    assert_eq!(report.deleted, 1);
    assert_eq!(report.skipped_future, 1);
    assert_eq!(report.bytes_deleted, 4);
    assert!(!expired.exists());
    assert!(boundary.exists());
    assert!(fresh.exists());
    assert!(future.exists());
}

#[test]
fn max_files_keeps_the_newest_files_per_module_and_prefix() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let mut files = Vec::new();
    for (index, day) in [1, 2, 3, 4, 5].into_iter().enumerate() {
        files.push(plant(
            root.path(),
            "app",
            &format!("main-2026-11-{day:02}.log"),
            days_ago(now, 10 - index as u64),
            1,
        ));
    }
    let worker = plant(
        root.path(),
        "app",
        "worker-downloads-2026-11-01.log",
        days_ago(now, 1),
        1,
    );
    let mut selected = policy(None);
    selected.max_files = Some(2);

    let report = sweep_root(root.path(), &selected, now, &ActiveFiles::new());

    assert_eq!(report.deleted, 3);
    assert!(!files[0].exists());
    assert!(!files[1].exists());
    assert!(!files[2].exists());
    assert!(files[3].exists());
    assert!(files[4].exists());
    assert!(worker.exists());
}

#[test]
fn max_bytes_deletes_oldest_first_and_keeps_the_newest_file() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let mut files = Vec::new();
    for index in 0..5 {
        files.push(plant(
            root.path(),
            "storage",
            &format!("main-2026-11-0{}.log", index + 1),
            days_ago(now, 6 - index),
            100,
        ));
    }
    let mut selected = policy(None);
    selected.max_bytes = Some(250);

    let report = sweep_root(root.path(), &selected, now, &ActiveFiles::new());

    assert_eq!(report.deleted, 3);
    assert_eq!(report.bytes_deleted, 300);
    assert!(!files[0].exists());
    assert!(!files[1].exists());
    assert!(!files[2].exists());
    assert!(files[3].exists());
    assert!(files[4].exists());
}

#[test]
fn only_allowlisted_flat_daily_names_are_deleted() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let valid = plant(
        root.path(),
        "app",
        "main-2026-11-01.log",
        minutes_ago(now, 60),
        1,
    );
    let invalid = [
        "notes.txt",
        "main-evil.log",
        "main-2026-13-40.log",
        "main-2026-02-30.log",
        "main-2026-1-01.log",
        "main-2026-11-01.log.gz",
        "worker--2026-11-01.log",
        "worker-BAD-2026-11-01.log",
    ];
    let mut preserved = Vec::new();
    for name in invalid {
        preserved.push(plant(root.path(), "app", name, minutes_ago(now, 60), 1));
    }
    let nested = planted_file(
        root.path(),
        "app/nested/main-2020-01-01.log",
        minutes_ago(now, 60),
        1,
    );
    let unknown_module = planted_file(
        root.path(),
        "custom/main-2020-01-01.log",
        minutes_ago(now, 60),
        1,
    );

    let report = sweep_root(
        root.path(),
        &policy(Some(Duration::ZERO)),
        now,
        &ActiveFiles::new(),
    );

    assert_eq!(report.deleted, 1);
    assert_eq!(report.skipped_nested, 1);
    assert!(!valid.exists());
    for file in &preserved {
        assert!(file.exists(), "{file:?}");
    }
    assert!(nested.exists());
    assert!(unknown_module.exists());
}

#[test]
fn a_currently_open_file_is_never_deleted() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let active_path = plant(
        root.path(),
        "app",
        "main-2026-11-01.log",
        days_ago(now, 30),
        1,
    );
    let active = ActiveFiles::new();
    active.insert(&active_path);

    let later = now + Duration::from_secs(5 * 365 * 86_400);
    let report = sweep_root(root.path(), &policy(Some(Duration::ZERO)), later, &active);

    assert!(active_path.exists());
    assert_eq!(report.skipped_active, 1);
    assert_eq!(report.deleted, 0);
}

#[test]
fn every_known_module_parses_a_worker_prefix_but_not_a_main_prefix() {
    assert_eq!(
        parse_log_file_name("main-2026-12-01.log").map(|(prefix, _)| prefix),
        Some("main".to_owned())
    );
    assert_eq!(
        parse_log_file_name("worker-java-discovery-2026-12-01.log").map(|(prefix, _)| prefix),
        Some("worker-java-discovery".to_owned())
    );
    assert!(parse_log_file_name("worker-downloads_2-2024-02-29.log").is_some());
    assert!(parse_log_file_name("worker-downloads-2024-02-30.log").is_none());
    assert!(parse_log_file_name("worker-downloads-2024-00-01.log").is_none());
}

#[cfg(unix)]
#[test]
fn symlinked_root_module_and_file_entries_are_skipped() {
    use std::os::unix::fs::symlink;

    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    let outside = plant(
        external.path(),
        "app",
        "main-2020-01-01.log",
        minutes_ago(now, 60),
        1,
    );

    let linked_root = root.path().join("linked-root");
    symlink(external.path(), &linked_root).unwrap();
    let root_report = sweep_root(
        &linked_root,
        &policy(Some(Duration::ZERO)),
        now,
        &ActiveFiles::new(),
    );
    assert!(root_report.root_rejected);
    assert!(outside.exists());

    let real_root = tempfile::tempdir().unwrap();
    let linked_module = real_root.path().join("app");
    symlink(external.path().join("app"), &linked_module).unwrap();
    let module_report = sweep_root(
        real_root.path(),
        &policy(Some(Duration::ZERO)),
        now,
        &ActiveFiles::new(),
    );
    assert!(module_report.skipped_symlink >= 1);
    assert!(outside.exists());

    let file_root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(file_root.path().join("app")).unwrap();
    let linked_file = file_root.path().join("app/main-2020-01-01.log");
    symlink(&outside, &linked_file).unwrap();
    let file_report = sweep_root(
        file_root.path(),
        &policy(Some(Duration::ZERO)),
        now,
        &ActiveFiles::new(),
    );
    assert!(file_report.skipped_symlink >= 1);
    assert!(outside.exists());
    assert!(linked_file.exists());
}

#[cfg(windows)]
#[test]
fn a_junctioned_module_directory_is_skipped() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    let outside = plant(
        external.path(),
        "app",
        "main-2020-01-01.log",
        minutes_ago(now, 60),
        1,
    );
    let link = root.path().join("app");
    let status = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(&link)
        .arg(external.path())
        .status();
    if !status.is_ok_and(|status| status.success()) {
        return;
    }
    let report = sweep_root(
        root.path(),
        &policy(Some(Duration::ZERO)),
        now,
        &ActiveFiles::new(),
    );
    assert!(report.skipped_symlink >= 1);
    assert!(outside.exists());
}

#[cfg(windows)]
#[test]
fn a_windows_locked_file_is_skipped_and_survives() {
    use std::os::windows::fs::OpenOptionsExt as _;

    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let path = plant(
        root.path(),
        "app",
        "main-2020-01-01.log",
        minutes_ago(now, 60),
        1,
    );
    let _locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();

    let report = sweep_root(
        root.path(),
        &policy(Some(Duration::ZERO)),
        now,
        &ActiveFiles::new(),
    );

    assert!(report.skipped_locked >= 1);
    assert!(path.exists());
}
