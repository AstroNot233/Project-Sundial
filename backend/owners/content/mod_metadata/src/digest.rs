// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use sha1_smol::Sha1;
use sha2::{Digest, Sha512};

use super::fingerprint_length;

/// SHA-1 and byte counts accumulated in a single pass over a file.
#[derive(Default)]
pub struct FileDigest {
    sha1: Sha1,
    length: u64,
    filtered_length: u64,
}

/// A complete file's SHA-1 and the lengths used to verify and fingerprint it.
#[derive(Debug, PartialEq, Eq)]
pub struct FileDigests {
    pub sha1: String,
    pub length: u64,
    pub filtered_length: u64,
}

impl FileDigest {
    pub fn update(&mut self, bytes: &[u8]) {
        self.sha1.update(bytes);
        self.length += bytes.len() as u64;
        self.filtered_length += fingerprint_length(bytes);
    }

    pub fn finish(self) -> FileDigests {
        FileDigests {
            sha1: self.sha1.digest().to_string(),
            length: self.length,
            filtered_length: self.filtered_length,
        }
    }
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
#[path = "../../../../../tests/backend/owners/content/mod_metadata/src/digest.rs"]
mod tests;
