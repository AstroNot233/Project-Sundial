// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Loaders and mod metadata.

mod fingerprint;

pub use fingerprint::{murmurhash2, sha1, sha512};

/// Which mod loader a version targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loader {
    Fabric,
    Forge,
    NeoForge,
    Quilt,
}
