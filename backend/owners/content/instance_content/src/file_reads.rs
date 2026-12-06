// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use axlauncher_content_index::{
    ContentPath, FileStamp, HashedFile, Sha1, fingerprint_file, hash_file, unix_nanos,
};
use axlauncher_domain::ResourceKind;
use tokio::{
    sync::Semaphore,
    task::{JoinError, JoinSet},
};
use tokio_util::sync::CancellationToken;

mod archives;
mod inventory;

pub use archives::{ArchivedFile, read_archives};
pub use inventory::Inventory;

const HASH_CONCURRENCY: usize = 2;
static HASH_READS: Semaphore = Semaphore::const_new(HASH_CONCURRENCY);

pub struct LocalHash {
    sha1: Sha1,
    kind: ResourceKind,
    path: Option<PathBuf>,
    stamp: Option<FileStamp>,
    filtered_length: Option<u64>,
}

impl LocalHash {
    pub(super) fn new(
        sha1: Sha1,
        kind: ResourceKind,
        path: PathBuf,
        stamp: Option<FileStamp>,
        filtered_length: Option<u64>,
    ) -> Self {
        Self {
            sha1,
            kind,
            path: Some(path),
            stamp,
            filtered_length,
        }
    }

    #[cfg(test)]
    pub(super) fn synthetic(sha1: Sha1) -> Self {
        Self {
            sha1,
            kind: ResourceKind::Mod,
            path: None,
            stamp: None,
            filtered_length: None,
        }
    }

    pub(super) fn digest(&self) -> Sha1 {
        self.sha1.clone()
    }

    pub fn is_mod(&self) -> bool {
        self.kind == ResourceKind::Mod
    }

    // A mod with the same hash as an earlier pack still needs its compatibility check.
    pub(super) fn mark_seen(&self, seen: &mut BTreeMap<Sha1, bool>) -> bool {
        let is_mod = self.is_mod();
        if seen
            .get(&self.sha1)
            .is_some_and(|&mod_seen| mod_seen || !is_mod)
        {
            return false;
        }
        seen.insert(self.sha1.clone(), is_mod);
        true
    }

    pub(super) fn matches(&self, reported: &str) -> bool {
        reported.eq_ignore_ascii_case(self.sha1.as_str())
    }

    pub(super) fn is_in(&self, hashes: &std::collections::BTreeSet<Sha1>) -> bool {
        hashes.contains(&self.sha1)
    }

    pub(super) fn cached_fingerprint(
        &self,
        cached: &std::collections::BTreeMap<Sha1, u32>,
    ) -> Option<u32> {
        cached.get(&self.sha1).copied()
    }

    pub(super) fn size(&self) -> Option<u64> {
        self.stamp.map(|stamp| stamp.size)
    }

    pub(super) async fn fingerprint(&self, stop: &CancellationToken) -> Option<u32> {
        let stamp = self.stamp?;
        let path = self.path.clone()?;
        let filtered = self.filtered_length;
        read(stop, move |stop| {
            read_fingerprint(&path, stamp, filtered, &stop)
        })
        .await
    }
}

fn read_fingerprint(
    path: &Path,
    stamp: FileStamp,
    filtered: Option<u64>,
    stop: &CancellationToken,
) -> Option<u32> {
    if !same_stamp(path, stamp) {
        return None;
    }
    let fingerprint = fingerprint_file(path, filtered, || stop.is_cancelled()).ok()?;
    same_stamp(path, stamp).then_some(fingerprint)
}

fn same_stamp(path: &Path, stamp: FileStamp) -> bool {
    let Ok(metadata) = path.symlink_metadata() else {
        return false;
    };
    metadata.is_file()
        && metadata.len() == stamp.size
        && metadata.modified().ok().and_then(unix_nanos) == Some(stamp.mtime_ns)
}

async fn hash(path: PathBuf, stop: &CancellationToken) -> Option<HashedFile> {
    read(stop, move |stop| {
        hash_file(&path, || stop.is_cancelled()).ok()
    })
    .await
}

async fn read<T: Send + 'static>(
    stop: &CancellationToken,
    operation: impl FnOnce(CancellationToken) -> Option<T> + Send + 'static,
) -> Option<T> {
    let permit = tokio::select! {
        biased;
        () = stop.cancelled() => return None,
        permit = HASH_READS.acquire() => permit.ok()?,
    };
    let stop = stop.clone();
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        operation(stop)
    })
    .await;
    result.ok().flatten()
}

type HashResult = (ContentPath, Option<HashedFile>);

/// The bounded hash work for one instance inventory.
pub struct HashQueue<'a> {
    waiting: std::vec::IntoIter<ContentPath>,
    pending: JoinSet<HashResult>,
    directory: &'a Path,
    stop: &'a CancellationToken,
}

impl<'a> HashQueue<'a> {
    pub fn new(directory: &'a Path, paths: Vec<ContentPath>, stop: &'a CancellationToken) -> Self {
        let mut queue = Self {
            waiting: paths.into_iter(),
            pending: JoinSet::new(),
            directory,
            stop,
        };
        for _ in 0..HASH_CONCURRENCY {
            queue.start_next();
        }
        queue
    }

    pub async fn next(&mut self) -> Option<Result<HashResult, JoinError>> {
        let result = self.pending.join_next().await?;
        if result.is_ok() {
            self.start_next();
        }
        Some(result)
    }

    fn start_next(&mut self) {
        if self.stop.is_cancelled() {
            return;
        }
        let Some(content_path) = self.waiting.next() else {
            return;
        };
        let path = self.directory.join(content_path.as_str());
        let stop = self.stop.clone();
        self.pending
            .spawn(async move { (content_path, hash(path, &stop).await) });
    }
}
