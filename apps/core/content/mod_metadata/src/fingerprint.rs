// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use sha1_smol::Sha1;
use sha2::{Digest, Sha512};

const MURMUR_MULTIPLIER: u32 = 0x5bd1_e995;

/// CurseForge fingerprints use MurmurHash2 with seed 1 and omit four whitespace bytes.
pub fn murmurhash2(bytes: &[u8]) -> u32 {
    let mut filtered = bytes
        .iter()
        .copied()
        .filter(|byte| !matches!(byte, b'\t' | b'\n' | b'\r' | b' '));
    let mut hash = 1 ^ filtered.clone().count() as u32;
    loop {
        let group: [Option<u8>; 4] = std::array::from_fn(|_| filtered.next());
        if group[0].is_none() {
            break;
        }
        let word = u32::from_le_bytes(group.map(Option::unwrap_or_default));
        if group[3].is_none() {
            hash = (hash ^ word).wrapping_mul(MURMUR_MULTIPLIER);
            break;
        }
        let word = word.wrapping_mul(MURMUR_MULTIPLIER);
        let word = (word ^ (word >> 24)).wrapping_mul(MURMUR_MULTIPLIER);
        hash = hash.wrapping_mul(MURMUR_MULTIPLIER) ^ word;
    }
    hash = (hash ^ (hash >> 13)).wrapping_mul(MURMUR_MULTIPLIER);
    hash ^ (hash >> 15)
}

/// The lowercase hexadecimal SHA-1 digest of the complete byte sequence.
pub fn sha1(bytes: &[u8]) -> String {
    Sha1::from(bytes).digest().to_string()
}

/// The lowercase hexadecimal SHA-512 digest of the complete byte sequence.
pub fn sha512(bytes: &[u8]) -> String {
    hex::encode(Sha512::digest(bytes))
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/content/mod_metadata/src/fingerprint.rs"]
mod tests;
