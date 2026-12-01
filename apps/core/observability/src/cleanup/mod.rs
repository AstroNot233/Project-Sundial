// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Bounded retention for the launcher's flat daily log files.
//!
//! The scanner accepts a caller-supplied logs root, so this module stays
//! independent of `axlauncher_storage_layout`. It never follows a link or
//! reparse point and only deletes names from the launcher's own file scheme.

mod active;
mod cleaner;
mod scan;

use std::time::Duration;

pub use active::ActiveFiles;
pub use cleaner::{CleanerHandle, CleanerTrigger};
pub(crate) use scan::is_redirect;
pub use scan::{SweepReport, sweep_module, sweep_root};

/// The age used when the launcher does not override file log retention.
pub const DEFAULT_RETENTION_DAYS: u64 = 7;

/// The delay between two periodic retention sweeps.
pub const DEFAULT_SWEEP_INTERVAL: Duration = Duration::from_secs(30 * 60);

/// Files touched more recently than this are left for a later sweep.
pub const DEFAULT_RECENT_MTIME_GUARD: Duration = Duration::from_secs(10 * 60);

/// One sweep examines at most this many entries in each module directory.
pub const DEFAULT_MAX_ENTRIES_PER_DIR: usize = 1_000;

/// Deletion rules for the flat daily log files.
///
/// Age, file-count and byte limits are independent: a file is removed when any
/// configured rule requires it. The byte limit keeps at least the newest file
/// so a small cap cannot erase the only usable diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetentionPolicy {
    pub max_age: Option<Duration>,
    pub max_files: Option<usize>,
    pub max_bytes: Option<u64>,
    pub sweep_interval: Duration,
    pub recent_mtime_guard: Duration,
    pub max_entries_per_dir: usize,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            max_age: Some(Duration::from_secs(DEFAULT_RETENTION_DAYS * 86_400)),
            max_files: None,
            max_bytes: None,
            sweep_interval: DEFAULT_SWEEP_INTERVAL,
            recent_mtime_guard: DEFAULT_RECENT_MTIME_GUARD,
            max_entries_per_dir: DEFAULT_MAX_ENTRIES_PER_DIR,
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/observability/src/cleanup/test_support.rs"]
mod test_support;
