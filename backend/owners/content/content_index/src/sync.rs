// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use crate::{Cache, CacheRow, ContentPath, FileStamp, Sha1};

/// The stat and optional toggle counterpart reported by the inventory owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanFile {
    path: ContentPath,
    size: u64,
    mtime_ns: Option<i64>,
    counterpart: Option<ContentPath>,
}

impl ScanFile {
    pub fn new(
        path: ContentPath,
        size: u64,
        mtime_ns: Option<i64>,
        counterpart: Option<ContentPath>,
    ) -> Self {
        Self {
            path,
            size,
            mtime_ns,
            counterpart,
        }
    }

    /// The instance-relative path reported by the scan.
    pub fn path(&self) -> &ContentPath {
        &self.path
    }

    /// The reusable hash for this exact path and stamp in the last inventory.
    pub fn cached_hash(&self, cache: &Cache) -> Option<Sha1> {
        let row = cache.get(&self.path)?;
        if !reusable(cache, self, row) {
            return None;
        }
        row.sha1.clone()
    }

    fn size(&self) -> u64 {
        self.size
    }

    /// Whether the last inventory still describes this path and its metadata.
    pub fn matches_cache(&self, cache: &Cache) -> bool {
        cache
            .get(&self.path)
            .is_some_and(|row| self.stamp() == Some(row.stamp))
    }

    fn stamp(&self) -> Option<FileStamp> {
        Some(FileStamp {
            size: self.size,
            mtime_ns: self.mtime_ns?,
        })
    }

    /// The path and stat needed to read a queued file.
    pub fn into_parts(self) -> (ContentPath, u64, Option<FileStamp>) {
        let stamp = self.stamp();
        (self.path, self.size, stamp)
    }

    fn reuse_toggle<'a>(
        &self,
        cache: &Cache,
        vanished: &mut BTreeMap<&ContentPath, &'a CacheRow>,
    ) -> Option<&'a CacheRow> {
        let counterpart = self.counterpart.as_ref()?;
        let row = vanished.get(counterpart)?;
        if !reusable(cache, self, row) {
            return None;
        }
        vanished.remove(counterpart)
    }

    fn rename_stamp(&self, cache: &Cache) -> Option<(FileStamp, &ContentPath)> {
        if cache.get(&self.path).is_some() {
            return None;
        }
        Some((self.stamp()?, &self.path))
    }
}

/// The files that can keep their hash, need hashing, or have disappeared.
#[derive(Debug, Default)]
pub struct SyncPlan {
    pub reused: BTreeMap<ContentPath, CacheRow>,
    pub needs_hash: Vec<ScanFile>,
    pub vanished: Vec<ContentPath>,
}

/// A stat-only reconciliation of the last cache with the current inventory.
pub fn plan(cache: &Cache, files: impl IntoIterator<Item = ScanFile>) -> SyncPlan {
    let mut files: BTreeMap<_, _> = files
        .into_iter()
        .map(|file| (file.path().clone(), file))
        .collect();
    let mut vanished: BTreeMap<_, _> = cache
        .entries()
        .filter(|(path, _)| !files.contains_key(*path))
        .collect();
    let mut output = SyncPlan::default();
    for (path, file) in &files {
        let row = match cache.get(path) {
            Some(row) => Some(row).filter(|row| reusable(cache, file, row)),
            None => file.reuse_toggle(cache, &mut vanished),
        };
        if let Some(row) = row {
            output.reused.insert(path.clone(), row.clone());
        }
    }
    files.retain(|path, _| !output.reused.contains_key(path));
    reuse_unique_renames(cache, &mut files, &mut vanished, &mut output.reused);
    output.needs_hash = files.into_values().collect();
    output.needs_hash.sort_by_key(ScanFile::size);
    output.vanished = vanished.into_keys().cloned().collect();
    output
}

fn reusable(cache: &Cache, file: &ScanFile, row: &CacheRow) -> bool {
    file.stamp() == Some(row.stamp) && row.sha1.is_some() && !cache.is_racy(row.stamp)
}

fn unique_by_stamp<'a>(
    paths: impl Iterator<Item = (FileStamp, &'a ContentPath)>,
) -> BTreeMap<FileStamp, Option<&'a ContentPath>> {
    let mut unique = BTreeMap::new();
    for (stamp, path) in paths {
        unique
            .entry(stamp)
            .and_modify(|entry| *entry = None)
            .or_insert(Some(path));
    }
    unique
}

fn reuse_unique_renames(
    cache: &Cache,
    files: &mut BTreeMap<ContentPath, ScanFile>,
    vanished: &mut BTreeMap<&ContentPath, &CacheRow>,
    reused: &mut BTreeMap<ContentPath, CacheRow>,
) {
    let old = unique_by_stamp(vanished.iter().map(|(path, row)| (row.stamp, *path)));
    let new = unique_by_stamp(files.values().filter_map(|file| file.rename_stamp(cache)));
    for (stamp, target) in new {
        let (Some(source), Some(target)) = (old.get(&stamp).copied().flatten(), target) else {
            continue;
        };
        let row = vanished[source];
        if reusable(cache, &files[target], row) {
            reused.insert(target.clone(), row.clone());
            vanished.remove(source);
        }
    }
    files.retain(|path, _| !reused.contains_key(path));
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/content_index/src/sync.rs"]
mod tests;
