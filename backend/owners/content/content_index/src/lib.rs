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
pub use hashing::{HashError, HashedFile, fingerprint_file, hash_file};
pub use index::{
    ContentIndex, Dependency, DependencyKind, Description, Freshen, IconFormat, IndexError,
    IndexSession, InstalledMatch, Lookup, PreparedIcon, ProjectRecord, UpdateKey, UpdateRecord,
    UpgradeVersions, VersionRecord,
};
pub use refs::{ContentPath, InvalidContentPath, InvalidSha1, Sha1};
pub use sync::{ScanFile, SyncPlan, plan};
pub use target::{Channel, Platform, ProjectRef, Target, VersionRef};
