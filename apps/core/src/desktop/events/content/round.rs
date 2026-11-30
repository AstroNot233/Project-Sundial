// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use axlauncher_content_index::{
    Cache, CacheRow, ContentPath, FileStamp, HashedFile, ScanFile, Sha1, hash_file, plan,
    unix_nanos,
};
use axlauncher_state::profile::{self, Resource, ResourceKind};
use axlauncher_storage::Document;
use tokio::{sync::Semaphore, task::JoinSet};
use tokio_util::sync::CancellationToken;

use super::{
    ContentEntry, ContentError, ContentInstance, ContentStage, RefreshMode, RefreshOutcome,
    RemoteCoverage, UpdateState,
    listing::{local_update_state, read_profile},
};

const HASH_CONCURRENCY: usize = 2;
const SAMPLE_INTERVAL: Duration = Duration::from_millis(250);
static HASH_READS: Semaphore = Semaphore::const_new(HASH_CONCURRENCY);

type Sample = Option<(Vec<ContentEntry>, usize)>;

struct Inventory {
    cache: Cache,
    files: BTreeMap<ContentPath, InventoryFile>,
    update: UpdateState,
    hashed: usize,
    reverified: bool,
}

struct InventoryFile {
    size: u64,
    stamp: Option<FileStamp>,
    sha1: Option<Sha1>,
    verify: bool,
}

pub(super) async fn run(
    instance: &ContentInstance,
    stop: &CancellationToken,
    _mode: RefreshMode,
    mut publish: impl FnMut(ContentStage, Sample) + Send,
) -> RefreshOutcome {
    publish(ContentStage::Scanning, None);
    match refresh(instance, stop, &mut publish).await {
        Ok(()) if stop.is_cancelled() => RefreshOutcome::Canceled,
        Ok(()) => RefreshOutcome::Completed(RemoteCoverage::Offline),
        Err(error) => RefreshOutcome::Failed(error.into()),
    }
}

async fn refresh(
    instance: &ContentInstance,
    stop: &CancellationToken,
    publish: &mut (impl FnMut(ContentStage, Sample) + Send),
) -> Result<(), ContentError> {
    let target = instance.clone();
    let (mut inventory, queue) = tokio::task::spawn_blocking(move || Inventory::scan(&target))
        .await
        .map_err(|_| ContentError::Runtime)??;
    publish(ContentStage::Hashing, inventory.sample());
    inventory
        .hash(instance.directory(), queue, stop, publish)
        .await?;
    publish(ContentStage::Finishing, inventory.sample());
    let target = instance.clone();
    tokio::task::spawn_blocking(move || inventory.save(&target))
        .await
        .map_err(|_| ContentError::Runtime)?
}

impl Inventory {
    fn scan(instance: &ContentInstance) -> Result<(Self, Vec<ContentPath>), ContentError> {
        let profile = read_profile(instance)?;
        let resources = profile::scan_kind(instance.directory(), ResourceKind::Mod)?;
        let cache = Cache::read(instance.directory())?;
        let plan = plan(&cache, resources.into_iter().filter_map(scan_file));
        let mut files: BTreeMap<_, _> = plan
            .reused
            .into_iter()
            .map(|(path, row)| {
                (
                    path,
                    InventoryFile {
                        size: row.stamp.size,
                        stamp: Some(row.stamp),
                        sha1: row.sha1,
                        verify: false,
                    },
                )
            })
            .collect();
        let mut queue = Vec::with_capacity(plan.needs_hash.len());
        for file in plan.needs_hash {
            let (path, size, stamp) = file.into_parts();
            let previous = cache.get(&path).filter(|row| Some(row.stamp) == stamp);
            let sha1 = previous.and_then(|row| row.sha1.clone());
            files.insert(
                path.clone(),
                InventoryFile {
                    size,
                    stamp,
                    verify: sha1.is_some(),
                    sha1,
                },
            );
            queue.push(path);
        }
        Ok((
            Self {
                cache,
                files,
                update: local_update_state(&profile),
                hashed: 0,
                reverified: false,
            },
            queue,
        ))
    }

    async fn hash(
        &mut self,
        directory: &Path,
        queue: Vec<ContentPath>,
        stop: &CancellationToken,
        publish: &mut (impl FnMut(ContentStage, Sample) + Send),
    ) -> Result<(), ContentError> {
        let mut queue = queue.into_iter();
        let mut pending = JoinSet::new();
        for _ in 0..HASH_CONCURRENCY {
            spawn_hash(&mut pending, &mut queue, directory, stop);
        }
        let mut last_sample = Instant::now();
        while let Some(result) = pending.join_next().await {
            let (path, result) = result.map_err(|_| ContentError::Runtime)?;
            self.record(&path, result);
            self.sample_if_due(&mut last_sample, publish);
            spawn_hash(&mut pending, &mut queue, directory, stop);
        }
        Ok(())
    }

    fn sample_if_due(&self, last: &mut Instant, publish: &mut impl FnMut(ContentStage, Sample)) {
        if last.elapsed() >= SAMPLE_INTERVAL {
            publish(ContentStage::Hashing, self.sample());
            *last = Instant::now();
        }
    }

    fn record(&mut self, path: &ContentPath, hashed: Option<HashedFile>) {
        let Some(hashed) = hashed else {
            return;
        };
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
        file.sha1 = Some(hashed.sha1);
        self.reverified |= std::mem::take(&mut file.verify);
        self.hashed += 1;
    }

    fn sample(&self) -> Sample {
        let entries = self
            .files
            .iter()
            .map(|(path, file)| {
                ContentEntry::local(path.as_str(), file.size, file.sha1.clone(), self.update)
            })
            .collect();
        Some((entries, self.hashed))
    }

    fn save(self, instance: &ContentInstance) -> Result<(), ContentError> {
        let rows = self
            .files
            .into_iter()
            .filter_map(|(path, file)| {
                let stamp = file.stamp?;
                let sha1 = file.sha1.filter(|_| !file.verify);
                Some((path, CacheRow { stamp, sha1 }))
            })
            .collect();
        let directory = instance.directory();
        let _lock = Document::try_lock_profile(directory).map_err(cache_lock_error)?;
        read_profile(instance)?;
        let written_at = unix_nanos(SystemTime::now())
            .ok_or_else(|| io::Error::other("clock outside content cache range"))?;
        self.cache
            .save(directory, &rows, written_at, self.reverified)?;
        Ok(())
    }
}

fn cache_lock_error(error: axlauncher_storage::LockError) -> ContentError {
    let error = io::Error::from(error);
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ContentError::InstanceChanged,
        _ => ContentError::Io(error),
    }
}

fn scan_file(resource: Resource) -> Option<ScanFile> {
    let toggle = profile::toggle_state(ResourceKind::Mod, &resource.relative_path)?;
    let counterpart = ContentPath::new(toggle.counterpart).ok();
    Some(ScanFile::new(
        ContentPath::new(resource.relative_path).ok()?,
        resource.size_bytes?,
        resource.modified.and_then(unix_nanos),
        counterpart,
    ))
}

fn spawn_hash(
    pending: &mut JoinSet<(ContentPath, Option<HashedFile>)>,
    queue: &mut impl Iterator<Item = ContentPath>,
    directory: &Path,
    stop: &CancellationToken,
) {
    if stop.is_cancelled() {
        return;
    }
    let Some(content_path) = queue.next() else {
        return;
    };
    let path = directory.join(content_path.as_str());
    let stop = stop.clone();
    pending.spawn(async move {
        let result = hash(&path, &stop).await;
        (content_path, result)
    });
}

async fn hash(path: &Path, stop: &CancellationToken) -> Option<HashedFile> {
    let permit = tokio::select! {
        biased;
        () = stop.cancelled() => return None,
        permit = HASH_READS.acquire() => permit.ok()?,
    };
    let path = path.to_owned();
    let stop = stop.clone();
    let result =
        tokio::task::spawn_blocking(move || hash_file(&path, || stop.is_cancelled())).await;
    drop(permit);
    result.ok()?.ok()
}
