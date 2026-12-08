// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeMap, io, path::Path};

use axlauncher_content_index::{
    Cache, ContentPath, FileStamp, HashedFile, ScanFile, Sha1, unix_nanos,
};
use axlauncher_domain::ResourceKind;
use tokio_util::sync::CancellationToken;

use super::{HashQueue, LocalHash};

pub struct ArchivedFile {
    path: ContentPath,
    stamp: FileStamp,
    sha1: Sha1,
    kind: ResourceKind,
    enabled: bool,
    filtered_length: Option<u64>,
}

/// Reads only archives whose exact paths and stamps have no reusable hash.
pub async fn read_archives(
    directory: &Path,
    cache: &Cache,
    files: impl IntoIterator<Item = (ScanFile, ResourceKind, bool)>,
) -> io::Result<Vec<ArchivedFile>> {
    let mut archives = Vec::new();
    let mut pending = BTreeMap::new();
    for (scan, kind, enabled) in files {
        let cached = scan.cached_hash(cache);
        let (path, _, stamp) = scan.into_parts();
        if let Some((sha1, stamp)) = cached.zip(stamp) {
            archives.push(ArchivedFile {
                path,
                stamp,
                sha1,
                kind,
                enabled,
                filtered_length: None,
            });
        } else {
            pending.insert(path, (kind, enabled));
        }
    }
    read_uncached(directory, pending, &mut archives).await?;
    Ok(archives)
}

async fn read_uncached(
    directory: &Path,
    mut pending: BTreeMap<ContentPath, (ResourceKind, bool)>,
    archives: &mut Vec<ArchivedFile>,
) -> io::Result<()> {
    let stop = CancellationToken::new();
    let _cancel_reads = stop.clone().drop_guard();
    let mut hashes = HashQueue::new(directory, pending.keys().cloned().collect(), &stop);
    while let Some(result) = hashes.next().await {
        let (path, hashed) = result.map_err(io::Error::other)?;
        let (kind, enabled) = pending
            .remove(&path)
            .ok_or_else(|| io::Error::other("hashed archive was not queued"))?;
        archives.push(archive_from_hash(path, kind, enabled, hashed)?);
    }
    Ok(())
}

fn archive_from_hash(
    path: ContentPath,
    kind: ResourceKind,
    enabled: bool,
    hashed: Option<HashedFile>,
) -> io::Result<ArchivedFile> {
    let file =
        hashed.ok_or_else(|| io::Error::other(format!("could not hash {}", path.as_str())))?;
    let mtime_ns = file.modified.and_then(unix_nanos).ok_or_else(|| {
        io::Error::other(format!(
            "could not read the modification time of {}",
            path.as_str()
        ))
    })?;
    Ok(ArchivedFile {
        path,
        stamp: FileStamp {
            size: file.size,
            mtime_ns,
        },
        sha1: file.sha1,
        kind,
        enabled,
        filtered_length: Some(file.filtered_length),
    })
}

impl ArchivedFile {
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn sha1(&self) -> &Sha1 {
        &self.sha1
    }

    pub fn local_hash(&self, directory: &Path) -> LocalHash {
        LocalHash::new(
            self.sha1.clone(),
            self.kind,
            directory.join(self.path.as_str()),
            Some(self.stamp),
            self.filtered_length,
        )
    }

    pub fn into_parts(self) -> (ContentPath, FileStamp, Sha1, bool) {
        (self.path, self.stamp, self.sha1, self.enabled)
    }
}
