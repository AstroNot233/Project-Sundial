// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Local file inventory and content metadata caches.

#![forbid(unsafe_code)]

mod cache;
mod clock;
mod hashing;
mod index;
mod refs;
mod sync;
mod target;

pub use cache::{Cache, CacheRow, FileStamp, unix_nanos};
pub use clock::Clock;
pub use hashing::{
    FullDigest, HashError, HashedFile, fingerprint_file, hash_file, hash_file_full, hash_reader,
};
pub use index::{
    CatalogMatch, ContentIndex, Dependency, DependencyKind, Description, Freshen, IconFormat,
    IndexError, IndexSession, InstalledMatch, Lookup, PreparedIcon, ProjectRecord, ProviderMatches,
    UpdateKey, UpdateRecord, UpgradeVersions, VersionRecord,
};
pub use refs::{ContentPath, InvalidContentPath, InvalidSha1, Sha1};
pub use sync::{ScanFile, SyncPlan, plan};
pub use target::{Channel, Target};
