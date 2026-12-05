// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{Fingerprint, fingerprint_length, murmurhash2};

#[test]
fn fingerprint_vectors_cover_every_tail_length_and_whitespace_filtering() {
    let cases: &[(&[u8], u32)] = &[
        (b"", 1_540_447_798),
        (b"a", 626_045_324),
        (b"ab", 1_692_487_918),
        (b"abc", 1_621_425_345),
        (b"abcd", 3_376_380_438),
        (b"abcde", 3_469_237_630),
        (b"ab\t c\nd\re", 3_469_237_630),
        (b"\xff\x00\x0b\x0c \x01", 3_931_497_633),
    ];
    for (bytes, expected) in cases {
        assert_eq!(murmurhash2(bytes), *expected);
        for split in 0..=bytes.len() {
            let mut fingerprint = Fingerprint::new(fingerprint_length(bytes));
            fingerprint.update(&bytes[..split]);
            fingerprint.update(&bytes[split..]);
            assert_eq!(fingerprint.finish(), *expected, "{bytes:?} at {split}");
        }
    }
}

#[test]
fn fingerprint_length_omits_only_the_four_curseforge_whitespace_bytes() {
    assert_eq!(fingerprint_length(b" \t\r\n"), 0);
    assert_eq!(fingerprint_length(b"\xff\x00\x0b\x0c \x01"), 5);
}

#[test]
fn fingerprint_words_can_span_several_chunks() {
    let bytes = b"ab\t c\nd\r\xef\xbb\xbf\x00xyz";
    let mut fingerprint = Fingerprint::new(fingerprint_length(bytes));
    for chunk in bytes.chunks(1) {
        fingerprint.update(chunk);
    }
    assert_eq!(fingerprint.finish(), murmurhash2(bytes));
}
