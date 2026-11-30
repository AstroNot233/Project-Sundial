// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use axlauncher_content_index::{
    FileStamp, HashedFile, Sha1, fingerprint_file, hash_file, unix_nanos,
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

pub(super) const HASH_CONCURRENCY: usize = 2;
static HASH_READS: Semaphore = Semaphore::const_new(HASH_CONCURRENCY);

pub(super) struct LocalHash {
    sha1: Sha1,
    path: Option<PathBuf>,
    stamp: Option<FileStamp>,
    filtered_length: Option<u64>,
}

impl LocalHash {
    pub(super) fn new(
        sha1: Sha1,
        path: PathBuf,
        stamp: Option<FileStamp>,
        filtered_length: Option<u64>,
    ) -> Self {
        Self {
            sha1,
            path: Some(path),
            stamp,
            filtered_length,
        }
    }

    #[cfg(test)]
    pub(super) fn synthetic(sha1: Sha1) -> Self {
        Self {
            sha1,
            path: None,
            stamp: None,
            filtered_length: None,
        }
    }

    pub(super) fn sha1(&self) -> &Sha1 {
        &self.sha1
    }

    pub(super) fn matches(&self, reported: &str) -> bool {
        reported.eq_ignore_ascii_case(self.sha1.as_str())
    }

    pub(super) fn is_in(&self, hashes: &std::collections::BTreeSet<Sha1>) -> bool {
        hashes.contains(&self.sha1)
    }

    pub(super) fn cached_fingerprint(
        &self,
        index: &axlauncher_content_index::ContentIndex,
    ) -> Result<Option<u32>, axlauncher_content_index::IndexError> {
        index.fingerprint(&self.sha1)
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

pub(super) async fn hash(path: PathBuf, stop: &CancellationToken) -> Option<HashedFile> {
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
    let result = tokio::task::spawn_blocking(move || operation(stop)).await;
    drop(permit);
    result.ok().flatten()
}
