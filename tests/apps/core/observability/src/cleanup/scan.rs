// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::{Duration, SystemTime};

use super::super::test_support::{days_ago, minutes_ago, plant, planted_file};
use super::*;
use crate::log_fs::open_log_file;

fn policy(max_age: Option<Duration>) -> RetentionPolicy {
    RetentionPolicy {
        max_age,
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
fn a_renamed_active_file_remains_protected_until_closed() {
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
    let directory =
        Dir::open_ambient_dir(root.path().join("app"), cap_std::ambient_authority()).unwrap();
    let (file, identity) = active
        .open_and_track(|| open_log_file(&directory, "main-2026-11-01.log"))
        .unwrap();
    let renamed = root.path().join("app/main-2026-11-02.log");
    std::fs::rename(active_path, &renamed).unwrap();

    let later = now + Duration::from_secs(5 * 365 * 86_400);
    let report = sweep_root(root.path(), &policy(Some(Duration::ZERO)), later, &active);

    assert!(renamed.exists());
    assert_eq!(report.skipped_active, 1);
    assert_eq!(report.deleted, 0);

    drop(file);
    active.remove(identity);
    let report = sweep_root(root.path(), &policy(Some(Duration::ZERO)), later, &active);
    assert_eq!(report.deleted, 1);
    assert!(!renamed.exists());
}

#[test]
fn a_replacement_with_the_same_size_and_mtime_is_preserved() {
    let root = tempfile::tempdir().unwrap();
    let modified = minutes_ago(SystemTime::now(), 60);
    let name = "main-2026-01-01.log";
    let original = plant(root.path(), "app", name, modified, 4);
    let directory =
        Dir::open_ambient_dir(root.path().join("app"), cap_std::ambient_authority()).unwrap();
    let stamp = EntryStamp::from_metadata(&directory.symlink_metadata(name).unwrap()).unwrap();
    std::fs::rename(original, root.path().join("app/renamed.log")).unwrap();
    let replacement = plant(root.path(), "app", name, modified, stamp.length as usize);
    let current = EntryStamp::from_metadata(&directory.symlink_metadata(name).unwrap()).unwrap();
    assert_eq!(current.length, stamp.length);
    assert_eq!(current.modified, stamp.modified);
    assert_ne!(current.identity, stamp.identity);

    assert!(!remove_if_unchanged(&directory, OsStr::new(name), stamp).unwrap());
    assert!(replacement.is_file());
}

#[test]
fn daily_names_accept_the_main_and_worker_prefixes() {
    assert_eq!(
        parse_log_file_name("main-2026-12-01.log").map(|(prefix, _)| prefix),
        Some("main")
    );
    assert_eq!(
        parse_log_file_name("worker-java-discovery-2026-12-01.log").map(|(prefix, _)| prefix),
        Some("worker-java-discovery")
    );
    assert!(parse_log_file_name("worker-downloads_2-2024-02-29.log").is_some());
    assert!(parse_log_file_name("worker-downloads-2024-02-30.log").is_none());
    assert!(parse_log_file_name("worker-downloads-2024-00-01.log").is_none());
}

#[test]
fn an_overlong_worker_prefix_is_never_deleted() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let kind = "a".repeat(49);
    let name = format!("worker-{kind}-2026-01-01.log");
    let path = plant(root.path(), "app", &name, minutes_ago(now, 60), 1);

    let report = sweep_root(
        root.path(),
        &policy(Some(Duration::ZERO)),
        now,
        &ActiveFiles::new(),
    );

    assert!(path.exists());
    assert_eq!(report.deleted, 0);
    assert_eq!(report.skipped_unknown, 1);
    assert!(parse_log_file_name(&name).is_none());
}

#[test]
fn a_bounded_scan_rotates_until_every_expired_file_is_examined() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    let mut files = Vec::new();
    for day in 1..=5 {
        files.push(plant(
            root.path(),
            "app",
            &format!("main-2026-01-0{day}.log"),
            minutes_ago(now, 60),
            1,
        ));
    }
    let mut selected = policy(Some(Duration::ZERO));
    selected.max_entries_per_dir = 2;
    let mut cursor = SweepCursor::default();
    let mut deleted = 0;
    for _ in 0..3 {
        deleted += sweep_root_with_cursor(
            root.path(),
            &selected,
            now,
            &ActiveFiles::new(),
            &mut cursor,
        )
        .deleted;
    }

    assert_eq!(deleted, 5);
    for file in files {
        assert!(!file.exists(), "{file:?}");
    }
}

#[test]
fn a_bounded_scan_reaches_an_expired_file_behind_preserved_files() {
    let now = SystemTime::now();
    let root = tempfile::tempdir().unwrap();
    for day in 1..=20 {
        plant(
            root.path(),
            "app",
            &format!("main-2026-02-{day:02}.log"),
            now,
            1,
        );
    }
    let module = root.path().join("app");
    let expired = std::fs::read_dir(&module)
        .unwrap()
        .last()
        .unwrap()
        .unwrap()
        .path();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&expired)
        .unwrap()
        .set_modified(minutes_ago(now, 60))
        .unwrap();
    let mut selected = policy(Some(Duration::from_secs(30 * 60)));
    selected.max_entries_per_dir = 3;
    let mut cursor = SweepCursor::default();
    let mut scanned = 0;
    for _ in 0..7 {
        scanned += sweep_root_with_cursor(
            root.path(),
            &selected,
            now,
            &ActiveFiles::new(),
            &mut cursor,
        )
        .scanned;
    }

    assert_eq!(scanned, 20);
    assert!(!expired.exists());
    assert_eq!(std::fs::read_dir(module).unwrap().count(), 19);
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
