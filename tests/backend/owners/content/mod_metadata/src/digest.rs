// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{FileDigest, FileDigests, sha1, sha512};

#[test]
fn sha_digests_include_whitespace_and_use_lowercase_hex() {
    let bytes = b"a b\tc\r\n";
    assert_eq!(sha1(bytes), "465a576c7a0751ebec662574f629da53e5e0e39f");
    assert_eq!(
        sha512(bytes),
        concat!(
            "d285506e329f89326ecefa489fa2e577a7301b9c6129bdd68ad989e10b26675df1",
            "7f0d0e85f4302a1675052e417cc8d72efab05431155d558a571b17c4e1ca25"
        )
    );
}

#[test]
fn streamed_sha1_and_lengths_match_the_complete_input_at_every_split() {
    let bytes = b"a b\tc\r\n\x0b\x0c";
    let expected = FileDigests {
        sha1: sha1(bytes),
        sha512: None,
        length: 9,
        filtered_length: 5,
    };
    for split in 0..=bytes.len() {
        let mut digest = FileDigest::default();
        digest.update(&bytes[..split]);
        digest.update(&bytes[split..]);
        assert_eq!(digest.finish(), expected, "split at {split}");
    }
}

#[test]
fn streamed_sha512_matches_the_complete_input_at_every_split() {
    let bytes = b"a b\tc\r\n\x0b\x0c";
    let expected = FileDigests {
        sha1: sha1(bytes),
        sha512: Some(sha512(bytes)),
        length: 9,
        filtered_length: 5,
    };
    for split in 0..=bytes.len() {
        let mut digest = FileDigest::with_sha512();
        digest.update(&bytes[..split]);
        digest.update(&bytes[split..]);
        assert_eq!(digest.finish(), expected, "split at {split}");
    }
}
