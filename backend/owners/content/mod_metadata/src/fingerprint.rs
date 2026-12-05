// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

const MURMUR_MULTIPLIER: u32 = 0x5bd1_e995;

/// CurseForge fingerprints use MurmurHash2 with seed 1 and omit four whitespace bytes.
pub fn murmurhash2(bytes: &[u8]) -> u32 {
    let mut fingerprint = Fingerprint::new(fingerprint_length(bytes));
    fingerprint.update(bytes);
    fingerprint.finish()
}

/// The number of bytes in a chunk that contribute to a CurseForge fingerprint.
pub fn fingerprint_length(bytes: &[u8]) -> u64 {
    fingerprint_bytes(bytes).count() as u64
}

fn fingerprint_bytes(bytes: &[u8]) -> impl Iterator<Item = u8> + '_ {
    bytes
        .iter()
        .copied()
        .filter(|byte| !matches!(byte, b'\t' | b'\n' | b'\r' | b' '))
}

/// A streaming CurseForge fingerprint seeded with the complete filtered length.
pub struct Fingerprint {
    hash: u32,
    tail: [u8; 4],
    tail_len: usize,
}

impl Fingerprint {
    /// `filtered_length` is the sum of `fingerprint_length` over all input chunks.
    pub fn new(filtered_length: u64) -> Self {
        Self {
            hash: 1 ^ filtered_length as u32,
            tail: [0; 4],
            tail_len: 0,
        }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        for byte in fingerprint_bytes(bytes) {
            self.push(byte);
        }
    }

    fn push(&mut self, byte: u8) {
        self.tail[self.tail_len] = byte;
        self.tail_len += 1;
        if self.tail_len != self.tail.len() {
            return;
        }
        let word = u32::from_le_bytes(self.tail).wrapping_mul(MURMUR_MULTIPLIER);
        let word = (word ^ (word >> 24)).wrapping_mul(MURMUR_MULTIPLIER);
        self.hash = self.hash.wrapping_mul(MURMUR_MULTIPLIER) ^ word;
        self.tail_len = 0;
    }

    pub fn finish(mut self) -> u32 {
        if self.tail_len != 0 {
            self.tail[self.tail_len..].fill(0);
            self.hash = (self.hash ^ u32::from_le_bytes(self.tail)).wrapping_mul(MURMUR_MULTIPLIER);
        }
        let hash = (self.hash ^ (self.hash >> 13)).wrapping_mul(MURMUR_MULTIPLIER);
        hash ^ (hash >> 15)
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/mod_metadata/src/fingerprint.rs"]
mod tests;
