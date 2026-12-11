// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use super::*;
use axlauncher_storage::ManagedFile;

const HASH: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

#[test]
fn cache_rows_round_trip_in_path_order() {
    let path = ContentPath::new("mods/second\t\r\n.jar".into()).unwrap();
    let first = ContentPath::new("mods/first.jar".into()).unwrap();
    let rows = BTreeMap::from([
        (
            path,
            CacheRow {
                stamp: FileStamp {
                    size: 3,
                    mtime_ns: -10,
                },
                sha1: Some(HASH.parse().unwrap()),
            },
        ),
        (
            first,
            CacheRow {
                stamp: FileStamp {
                    size: 0,
                    mtime_ns: 40,
                },
                sha1: None,
            },
        ),
    ]);
    let encoded = encode(&rows, 55);
    assert_eq!(
        encoded,
        format!(
            "axlcache\t1\t55\nmods/first.jar\t0\t40\t\nmods/second\\t\\r\\n.jar\t3\t-10\t{HASH}\n"
        )
    );
    assert_eq!(decode(encoded.as_bytes()).unwrap().rows, rows);
    assert_eq!(
        unescape(r"mods/with\\backslash.jar").unwrap(),
        r"mods/with\backslash.jar"
    );
}

#[test]
fn bad_headers_discard_the_cache() {
    for header in ["axlcache\t2\t1", "axlcache\t1\twrong", "something else"] {
        let text = format!("{header}\nmods/a.jar\t0\t0\t{HASH}\n");
        assert!(decode(text.as_bytes()).unwrap().rows.is_empty());
    }
}

#[test]
fn malformed_rows_are_skipped_and_the_first_duplicate_wins() {
    let text = format!(
        concat!(
            "axlcache\t1\t17\n",
            "mods/a.jar\t1\t2\t{}\n",
            "mods/a.jar\t9\t9\t\n",
            "/absolute.jar\t0\t0\t\n",
            "C:/absolute.jar\t0\t0\t\n",
            "mods/../escape.jar\t0\t0\t\n",
            "mods/escape\\s.jar\t0\t0\t\n",
            "mods/b.jar\t0\tnan\t\n",
            "mods/c.jar\t-1\t0\t\n",
            "mods/d.jar\t0\t0\tbadsha\n",
            "mods/e.jar\t0\t0\t\textra\n",
        ),
        HASH.to_ascii_uppercase()
    );
    let mut bytes = text.into_bytes();
    bytes.extend_from_slice(b"mods/\xff.jar\t0\t0\t\nmods/z.jar\t0\t0\t");
    let cache = decode(bytes.as_slice()).unwrap();
    let paths: Vec<_> = cache.rows.keys().map(ContentPath::as_str).collect();
    assert_eq!(paths, ["mods/a.jar", "mods/z.jar"]);
    let first = &cache.rows[&ContentPath::new("mods/a.jar".into()).unwrap()];
    assert_eq!(first.stamp.size, 1);
    assert_eq!(first.sha1.as_ref().unwrap().as_str(), HASH);
}

#[test]
fn unchanged_rows_leave_the_written_time_untouched() {
    let instance = tempfile::tempdir().unwrap();
    let path = ManagedFile::InstanceContentCache.path(instance.path());
    let cache = Cache::read(&path).unwrap();
    assert!(!cache.save(&path, &cache.rows, 2, false).unwrap());
    assert!(!path.exists());

    let rows = decode(b"axlcache\t1\t0\nmods/a.jar\t0\t0\t\n".as_slice()).unwrap();
    assert!(cache.save(&path, &rows.rows, 3, false).unwrap());
    let saved = Cache::read(&path).unwrap();
    assert!(!saved.save(&path, &saved.rows, 4, false).unwrap());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "axlcache\t1\t3\nmods/a.jar\t0\t0\t\n"
    );
    assert!(saved.save(&path, &saved.rows, 5, true).unwrap());
    assert_eq!(Cache::read(&path).unwrap().written_at, 5);
}

#[test]
fn a_renamed_row_keeps_its_stamp_hash_and_write_time() {
    let instance = tempfile::tempdir().unwrap();
    let path = ManagedFile::InstanceContentCache.path(instance.path());
    let rows = decode(
        format!(
            "axlcache	1	7
mods/a.jar	3	4	{HASH}
"
        )
        .as_bytes(),
    )
    .unwrap();
    assert!(rows.save(&path, &rows.rows, 7, true).unwrap());
    let cache = Cache::read(&path).unwrap();
    let from = ContentPath::new("mods/a.jar".into()).unwrap();
    let to = ContentPath::new("mods/a.jar.disabled".into()).unwrap();
    assert!(cache.save_renamed(&path, &from, to.clone()).unwrap());
    let renamed = Cache::read(&path).unwrap();
    assert_eq!(renamed.written_at, 7);
    assert!(renamed.get(&from).is_none());
    assert_eq!(renamed.get(&to), cache.get(&from));
    let missing = ContentPath::new("mods/missing.jar".into()).unwrap();
    assert!(!renamed.save_renamed(&path, &missing, from).unwrap());
}

#[test]
fn nanoseconds_are_signed_and_preserve_subsecond_precision() {
    let duration = Duration::new(3, 100);
    assert_eq!(unix_nanos(UNIX_EPOCH + duration), Some(3_000_000_100));
    assert_eq!(unix_nanos(UNIX_EPOCH - duration), Some(-3_000_000_100));
}
