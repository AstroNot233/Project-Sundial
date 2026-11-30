// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Local file inventory and content metadata caches.

#![forbid(unsafe_code)]

mod cache;
mod hashing;
mod refs;
mod sync;

pub use cache::{Cache, CacheRow, FileStamp, unix_nanos};
pub use hashing::{HashError, HashedFile, fingerprint_file, hash_file};
pub use refs::{ContentPath, InvalidContentPath, InvalidSha1, Sha1};
pub use sync::{ScanFile, SyncPlan, plan};
