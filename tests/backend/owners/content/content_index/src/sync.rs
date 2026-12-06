// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_storage::ManagedFile;

const HASH: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const OTHER_HASH: &str = "0000000000000000000000000000000000000000";

fn path(name: &str) -> ContentPath {
    ContentPath::new(format!("mods/{name}")).unwrap()
}

fn file(name: &str, size: u64, mtime_ns: i64, counterpart: Option<&str>) -> ScanFile {
    ScanFile {
        path: path(name),
        size,
        mtime_ns: Some(mtime_ns),
        counterpart: counterpart.map(path),
    }
}

fn cached(written_at: i64, entries: &[(&str, u64, i64, &str)]) -> Cache {
    let root = tempfile::tempdir().unwrap();
    let mut document = format!("axlcache\t1\t{written_at}\n");
    for (name, size, time, hash) in entries {
        document.push_str(&format!("mods/{name}\t{size}\t{time}\t{hash}\n"));
    }
    std::fs::write(
        ManagedFile::InstanceContentCache.path(root.path()),
        document,
    )
    .unwrap();
    Cache::read(&ManagedFile::InstanceContentCache.path(root.path())).unwrap()
}

#[test]
fn stable_hashes_are_kept_and_changed_files_are_ordered_by_size() {
    let cache = cached(
        5_000_000_000,
        &[
            ("same.jar", 3, 4, HASH),
            ("changed.jar", 8, 9, HASH),
            ("deleted.jar", 2, 3, HASH),
        ],
    );
    let same = file("same.jar", 3, 4, None);
    let changed = file("changed.jar", 8, 10, None);
    let small = file("new.jar", 1, 80, None);
    let unknown_time = ScanFile {
        mtime_ns: None,
        ..file("unknown.jar", 4, 0, None)
    };
    let result = plan(
        &cache,
        [same, changed.clone(), small.clone(), unknown_time.clone()],
    );
    assert_eq!(
        result.reused.keys().collect::<Vec<_>>(),
        [&path("same.jar")]
    );
    assert_eq!(result.needs_hash, [small, unknown_time, changed]);
    assert_eq!(result.vanished, [path("deleted.jar")]);
}

#[test]
fn toggle_counterparts_take_precedence_over_the_generic_rename() {
    let cache = cached(
        5_000_000_000,
        &[("one.jar", 1, 2, HASH), ("two.jar", 1, 2, OTHER_HASH)],
    );
    let result = plan(
        &cache,
        [
            file("one.jar.disabled", 1, 2, Some("one.jar")),
            file("renamed.jar", 1, 2, None),
        ],
    );
    assert_eq!(
        result.reused[&path("one.jar.disabled")]
            .sha1
            .as_ref()
            .unwrap()
            .as_str(),
        HASH
    );
    assert_eq!(
        result.reused[&path("renamed.jar")]
            .sha1
            .as_ref()
            .unwrap()
            .as_str(),
        OTHER_HASH
    );
    assert!(result.needs_hash.is_empty());
    assert!(result.vanished.is_empty());
}

#[test]
fn renames_need_a_unique_source_and_destination() {
    let first = file("first.jar", 1, 2, None);
    let second = file("second.jar", 1, 2, None);
    let one_old = cached(5_000_000_000, &[("old.jar", 1, 2, HASH)]);
    let two_old = cached(
        5_000_000_000,
        &[("old.jar", 1, 2, HASH), ("other.jar", 1, 2, HASH)],
    );
    assert_eq!(plan(&one_old, [first.clone()]).reused.len(), 1);
    assert!(plan(&two_old, [first.clone()]).reused.is_empty());
    assert!(plan(&one_old, [first, second]).reused.is_empty());
}

#[test]
fn racy_hashes_are_queued_then_reused_after_verification_outside_the_window() {
    let recent = file("recent.jar", 1, 4_999_999_999, None);
    let future = file("future.jar", 1, 5_000_000_001, None);
    let boundary = file("boundary.jar", 1, 3_000_000_000, None);
    let entries = [
        ("recent.jar", 1, recent.mtime_ns.unwrap(), HASH),
        ("future.jar", 1, future.mtime_ns.unwrap(), HASH),
        ("boundary.jar", 1, boundary.mtime_ns.unwrap(), HASH),
    ];
    let initial = cached(5_000_000_000, &entries);
    assert!(recent.cached_hash(&initial).is_none());
    assert_eq!(boundary.cached_hash(&initial).unwrap().as_str(), HASH);
    assert!(
        file("boundary.jar", 2, 3_000_000_000, None)
            .cached_hash(&initial)
            .is_none()
    );
    let result = plan(&initial, [recent.clone(), future, boundary]);
    assert_eq!(result.needs_hash, std::slice::from_ref(&recent));
    assert_eq!(result.reused.len(), 2);
    assert!(initial.get(&path("recent.jar")).unwrap().sha1.is_some());

    let root = tempfile::tempdir().unwrap();
    assert!(
        initial
            .save(
                &ManagedFile::InstanceContentCache.path(root.path()),
                &initial
                    .entries()
                    .map(|(path, row)| (path.clone(), row.clone()))
                    .collect(),
                7_000_000_001,
                true
            )
            .unwrap()
    );
    let verified = Cache::read(&ManagedFile::InstanceContentCache.path(root.path())).unwrap();
    assert!(plan(&verified, [recent]).needs_hash.is_empty());
}
