// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The cached identity a content operation uses to detect changed files.

use std::time::{Duration, UNIX_EPOCH};

use axlauncher_content_index::{Cache, ContentPath, Sha1};
use axlauncher_instance_content::ContentEntry;
use axlauncher_state::profile::{self, ContentFileStamp, ResourceKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentSelection {
    pub relative_path: String,
    pub sha1: Option<Sha1>,
}

impl From<&ContentEntry> for ContentSelection {
    fn from(entry: &ContentEntry) -> Self {
        Self {
            relative_path: entry.relative_path.clone(),
            sha1: entry.sha1.clone(),
        }
    }
}

impl ContentSelection {
    pub(super) fn stamp(&self, cache: &Cache) -> Option<ContentFileStamp> {
        if profile::content_kind(&self.relative_path) != Some(ResourceKind::Mod) {
            return None;
        }
        let path = ContentPath::new(self.relative_path.clone()).ok()?;
        let row = cache.get(&path).filter(|row| row.sha1 == self.sha1)?;
        let duration = Duration::from_nanos(row.stamp.mtime_ns.unsigned_abs());
        let modified = if row.stamp.mtime_ns < 0 {
            UNIX_EPOCH.checked_sub(duration)
        } else {
            UNIX_EPOCH.checked_add(duration)
        }?;
        Some(ContentFileStamp {
            size: row.stamp.size,
            modified,
        })
    }
}
