// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Loaders and mod metadata.

mod digest;
mod fingerprint;
mod manifest;
pub use manifest::{ModManifest, read_manifest};

pub use digest::{FileDigest, FileDigests, sha1, sha512};
pub use fingerprint::{Fingerprint, fingerprint_length, murmurhash2};

/// Which mod loader a version targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loader {
    Fabric,
    Forge,
    NeoForge,
    Quilt,
}
