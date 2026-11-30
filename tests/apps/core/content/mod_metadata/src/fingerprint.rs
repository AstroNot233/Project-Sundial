// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{murmurhash2, sha1, sha512};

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
    }
}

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
