// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::path::Path;

use axlauncher_content_index::{
    Cache, CacheRow, ContentPath, FileStamp, HashedFile, ScanFile, Sha1, plan, unix_nanos,
};
use axlauncher_domain::ResourceKind;

use crate::{ContentEntry, UpdateState};

use super::LocalHash;

/// A reconciled local file list and the hashes observed in this round.
pub struct Inventory {
    files: BTreeMap<ContentPath, InventoryFile>,
    hashed: usize,
    reverified: bool,
}

struct InventoryFile {
    kind: ResourceKind,
    size: u64,
    stamp: Option<FileStamp>,
    sha1: Option<Sha1>,
    enabled: bool,
    verify: bool,
}

impl Inventory {
    /// The current files and the paths that still need hashing.
    pub fn from_scan(
        cache: &Cache,
        files: impl IntoIterator<Item = (ScanFile, ResourceKind, bool)>,
    ) -> (Self, Vec<ContentPath>) {
        let mut states = BTreeMap::new();
        let scans = files.into_iter().map(|(scan, kind, enabled)| {
            states.insert(scan.path().clone(), (kind, enabled));
            scan
        });
        let plan = plan(cache, scans);
        let mut files: BTreeMap<_, _> = plan
            .reused
            .into_iter()
            .map(|(path, row)| {
                let (kind, enabled) = states[&path];
                let entry = InventoryFile {
                    kind,
                    size: row.stamp.size,
                    stamp: Some(row.stamp),
                    sha1: row.sha1,
                    enabled,
                    verify: false,
                };
                (path, entry)
            })
            .collect();
        let mut queue = Vec::with_capacity(plan.needs_hash.len());
        for file in plan.needs_hash {
            let (path, size, stamp) = file.into_parts();
            let (kind, enabled) = states[&path];
            let previous = cache.get(&path).filter(|row| Some(row.stamp) == stamp);
            let sha1 = previous.and_then(|row| row.sha1.clone());
            files.insert(
                path.clone(),
                InventoryFile {
                    kind,
                    size,
                    stamp,
                    enabled,
                    verify: sha1.is_some(),
                    sha1,
                },
            );
            queue.push(path);
        }
        (
            Self {
                files,
                hashed: 0,
                reverified: false,
            },
            queue,
        )
    }

    pub fn cached_hashes<'a>(
        &'a self,
        directory: &'a Path,
    ) -> impl Iterator<Item = LocalHash> + 'a {
        self.files.iter().filter_map(move |(path, file)| {
            let sha1 = file.sha1.as_ref().filter(|_| !file.verify)?.clone();
            Some(LocalHash::new(
                sha1,
                file.kind,
                directory.join(path.as_str()),
                file.stamp,
                None,
            ))
        })
    }

    pub fn record_hash(
        &mut self,
        directory: &Path,
        path: &ContentPath,
        hashed: HashedFile,
    ) -> LocalHash {
        let file = self
            .files
            .get_mut(path)
            .expect("planned file remains in inventory");
        file.size = hashed.size;
        file.stamp = hashed
            .modified
            .and_then(unix_nanos)
            .map(|mtime_ns| FileStamp {
                size: hashed.size,
                mtime_ns,
            });
        let hash = LocalHash::new(
            hashed.sha1.clone(),
            file.kind,
            directory.join(path.as_str()),
            file.stamp,
            Some(hashed.filtered_length),
        );
        file.sha1 = Some(hashed.sha1);
        self.reverified |= std::mem::take(&mut file.verify);
        self.hashed += 1;
        hash
    }

    pub fn entries(&self, update: &UpdateState) -> Vec<ContentEntry> {
        self.files
            .iter()
            .map(|(path, file)| {
                ContentEntry::local(
                    path.as_str(),
                    file.kind,
                    file.size,
                    file.sha1.clone(),
                    file.enabled,
                    update.clone(),
                )
            })
            .collect()
    }

    pub fn counts(&self) -> (usize, usize) {
        (self.files.len(), self.hashed)
    }

    pub fn cache_rows(&self) -> (BTreeMap<ContentPath, CacheRow>, bool) {
        let rows = self
            .files
            .iter()
            .filter_map(|(path, file)| {
                let stamp = file.stamp?;
                let sha1 = file.sha1.clone().filter(|_| !file.verify);
                Some((path.clone(), CacheRow { stamp, sha1 }))
            })
            .collect();
        (rows, self.reverified)
    }
}
