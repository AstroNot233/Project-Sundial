// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::Cell;

use axlauncher_mod_metadata::{murmurhash2, sha1, sha512};

use super::*;

#[test]
fn file_digest_and_fingerprints_match_the_slice_functions() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("example.jar");
    let bytes = b"a b\r c\nx\t\x00".repeat(CHUNK_SIZE / 2);
    fs::write(&path, &bytes).unwrap();
    let hashed = hash_file(&path, || false).unwrap();
    assert_eq!(hashed.sha1.as_str(), sha1(&bytes));
    assert_eq!(hashed.size, bytes.len() as u64);
    assert_eq!(hashed.filtered_length, fingerprint_length(&bytes));
    for length in [Some(hashed.filtered_length), None, Some(5)] {
        assert_eq!(
            fingerprint_file(&path, length, || false).unwrap(),
            murmurhash2(&bytes)
        );
    }
}

#[test]
fn an_in_progress_read_checks_for_cancellation_between_chunks() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("example.jar");
    fs::write(&path, vec![1; CHUNK_SIZE * 2]).unwrap();
    let checks = Cell::new(0);
    let result = hash_file(&path, || {
        checks.set(checks.get() + 1);
        checks.get() >= 4
    });
    assert!(matches!(result, Err(HashError::Canceled)));
}

#[test]
fn a_read_retries_once_after_the_file_changes() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("example.jar");
    fs::write(&path, b"abc").unwrap();
    let checks = Cell::new(0);
    let result = hash_file(&path, || {
        checks.set(checks.get() + 1);
        if checks.get() == 3 {
            fs::write(&path, b"abcd").unwrap();
        }
        false
    });
    let hashed = result.unwrap();
    assert_eq!(hashed.sha1.as_str(), sha1(b"abcd"));
    assert_eq!(hashed.size, 4);
}

#[test]
fn a_file_that_changes_in_both_attempts_is_unstable() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("example.jar");
    fs::write(&path, b"abc").unwrap();
    let checks = Cell::new(0);
    let result = hash_file(&path, || {
        checks.set(checks.get() + 1);
        match checks.get() {
            3 => fs::write(&path, b"abcd").unwrap(),
            6 => fs::write(&path, b"abcde").unwrap(),
            _ => (),
        }
        false
    });
    assert!(matches!(result, Err(HashError::Unstable)));
}

#[test]
fn the_full_digest_publishes_sha512_from_the_same_read() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("example.jar");
    let bytes = b"a b\r c\nx\t\x00".repeat(CHUNK_SIZE / 2);
    fs::write(&path, &bytes).unwrap();
    let hashed = hash_file_full(&path, || false).unwrap();
    assert_eq!(hashed.sha1.as_str(), sha1(&bytes));
    assert_eq!(hashed.sha512, sha512(&bytes));
    assert_eq!(hashed.size, bytes.len() as u64);
    assert_eq!(hashed.filtered_length, fingerprint_length(&bytes));
}

#[test]
fn the_full_digest_honours_cancellation() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("example.jar");
    fs::write(&path, vec![1; CHUNK_SIZE]).unwrap();
    assert!(matches!(
        hash_file_full(&path, || true),
        Err(HashError::Canceled)
    ));
}
