// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use axlauncher_content_index::{
    Cache, CacheRow, ContentPath, FileStamp, HashedFile, ScanFile, Sha1, Target, plan, unix_nanos,
};
use axlauncher_event::EventId;
use axlauncher_instance_content::{
    file_reads::{HASH_CONCURRENCY, LocalHash, hash},
    targets,
};
use axlauncher_state::profile::{self, Resource, ResourceKind};
use axlauncher_storage::{DataDir, Document};
use tokio::{sync::mpsc, task::JoinSet};
use tokio_util::sync::CancellationToken;

use super::{
    ContentEntry, ContentError, ContentInstance, ContentStage, RefreshMode, RefreshOutcome,
    RemoteCoverage, UpdateState, adapters,
    listing::{game_target, local_update_state, read_profile},
    timing,
};

const SAMPLE_INTERVAL: Duration = Duration::from_millis(250);

type Sample = Option<(Vec<ContentEntry>, usize, usize)>;

struct Inventory {
    cache: Cache,
    files: BTreeMap<ContentPath, InventoryFile>,
    update: UpdateState,
    target: Option<Target>,
    hashed: usize,
    resolved: usize,
    reverified: bool,
}

struct InventoryFile {
    size: u64,
    stamp: Option<FileStamp>,
    sha1: Option<Sha1>,
    verify: bool,
}

pub(super) async fn run(
    data: &DataDir,
    instance: &ContentInstance,
    stop: &CancellationToken,
    mode: RefreshMode,
    ticket: EventId,
    mut publish: impl FnMut(ContentStage, Sample) + Send,
) -> RefreshOutcome {
    publish(ContentStage::Scanning, None);
    match refresh(data, instance, stop, mode, ticket, &mut publish).await {
        Ok(_) if stop.is_cancelled() => RefreshOutcome::Canceled,
        Ok(coverage) => RefreshOutcome::Completed(coverage),
        Err(error) => RefreshOutcome::Failed(error.into()),
    }
}

async fn refresh(
    data: &DataDir,
    instance: &ContentInstance,
    stop: &CancellationToken,
    mode: RefreshMode,
    ticket: EventId,
    publish: &mut (impl FnMut(ContentStage, Sample) + Send),
) -> Result<RemoteCoverage, ContentError> {
    let (mut inventory, queue) = Inventory::scan_timed(instance.clone(), ticket).await?;
    publish(ContentStage::Hashing, inventory.sample());
    let (send_hash, hashes) = mpsc::unbounded_channel();
    let (send_progress, mut progress) = mpsc::unbounded_channel();
    inventory.send_cached(instance.directory(), &send_hash);
    let remote = adapters::start_desktop(
        data.clone(),
        hashes,
        send_progress,
        mode,
        inventory.target(),
        stop.clone(),
        ticket,
    );
    let mut work = HashWork {
        stop,
        send: send_hash,
        progress: &mut progress,
    };
    let hash_started = Instant::now();
    inventory
        .hash(instance.directory(), queue, &mut work, publish)
        .await?;
    timing::record(
        ticket,
        "inventory.hash",
        hash_started,
        format_args!("hashed={}", inventory.hashed),
    );
    drop(work);
    let cache = inventory.stage_cache();
    let target = instance.clone();
    let save = tokio::task::spawn_blocking(move || cache.save_timed(&target, ticket));
    let drain_started = Instant::now();
    while let Some(count) = progress.recv().await {
        inventory.publish_resolved(count, publish);
    }
    timing::record(
        ticket,
        "refresh.await_index_worker",
        drain_started,
        format_args!("resolved={}", inventory.resolved),
    );
    let finishing_started = Instant::now();
    publish(ContentStage::Finishing, inventory.sample());
    save.await.map_err(|_| ContentError::Runtime)??;
    let coverage = remote.await.unwrap_or(RemoteCoverage::Offline);
    timing::record(
        ticket,
        "refresh.finishing",
        finishing_started,
        format_args!("coverage={coverage:?}"),
    );
    Ok(coverage)
}

struct HashWork<'a> {
    stop: &'a CancellationToken,
    send: mpsc::UnboundedSender<LocalHash>,
    progress: &'a mut mpsc::UnboundedReceiver<usize>,
}

struct CacheWrite {
    cache: Cache,
    rows: BTreeMap<ContentPath, CacheRow>,
    reverified: bool,
}

impl Inventory {
    async fn scan_timed(
        instance: ContentInstance,
        ticket: EventId,
    ) -> Result<(Self, Vec<ContentPath>), ContentError> {
        let started = Instant::now();
        let (inventory, queue) = tokio::task::spawn_blocking(move || Self::scan(&instance))
            .await
            .map_err(|_| ContentError::Runtime)??;
        timing::record(
            ticket,
            "inventory.scan",
            started,
            format_args!(
                "files={} hash_queued={}",
                inventory.files.len(),
                queue.len()
            ),
        );
        Ok((inventory, queue))
    }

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
                target: profile
                    .game()
                    .and_then(|game| targets::target(&game_target(game))),
                hashed: 0,
                resolved: 0,
                reverified: false,
            },
            queue,
        ))
    }

    fn target(&self) -> Option<Target> {
        self.target.clone()
    }

    async fn hash(
        &mut self,
        directory: &Path,
        queue: Vec<ContentPath>,
        work: &mut HashWork<'_>,
        publish: &mut (impl FnMut(ContentStage, Sample) + Send),
    ) -> Result<(), ContentError> {
        let mut queue = queue.into_iter();
        let mut pending = JoinSet::new();
        for _ in 0..HASH_CONCURRENCY {
            spawn_hash(&mut pending, &mut queue, directory, work.stop);
        }
        let mut last_sample = Instant::now();
        while let Some(result) = self.next_hash(&mut pending, work.progress, publish).await {
            let (path, result) = result.map_err(|_| ContentError::Runtime)?;
            self.record(&path, result, directory, &work.send);
            self.sample_if_due(&mut last_sample, publish);
            spawn_hash(&mut pending, &mut queue, directory, work.stop);
        }
        Ok(())
    }

    async fn next_hash(
        &mut self,
        pending: &mut JoinSet<HashResult>,
        progress: &mut mpsc::UnboundedReceiver<usize>,
        publish: &mut (impl FnMut(ContentStage, Sample) + Send),
    ) -> Option<Result<HashResult, tokio::task::JoinError>> {
        loop {
            tokio::select! {
                Some(count) = progress.recv() => {
                    self.publish_resolved(count, publish);
                }
                result = pending.join_next() => return result,
            }
        }
    }

    fn publish_resolved(&mut self, count: usize, publish: &mut impl FnMut(ContentStage, Sample)) {
        self.resolved += count;
        publish(ContentStage::Resolving, self.sample());
    }

    fn send_cached(&self, directory: &Path, send: &mpsc::UnboundedSender<LocalHash>) {
        for (path, file) in self
            .files
            .iter()
            .filter(|(_, file)| !file.verify && file.sha1.is_some())
        {
            let sha1 = file.sha1.clone().expect("cached digest");
            let _ = send.send(LocalHash::new(
                sha1,
                directory.join(path.as_str()),
                file.stamp,
                None,
            ));
        }
    }

    fn sample_if_due(&self, last: &mut Instant, publish: &mut impl FnMut(ContentStage, Sample)) {
        if last.elapsed() >= SAMPLE_INTERVAL {
            publish(ContentStage::Hashing, self.sample());
            *last = Instant::now();
        }
    }

    fn record(
        &mut self,
        path: &ContentPath,
        hashed: Option<HashedFile>,
        directory: &Path,
        send: &mpsc::UnboundedSender<LocalHash>,
    ) {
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
        let _ = send.send(LocalHash::new(
            hashed.sha1.clone(),
            directory.join(path.as_str()),
            file.stamp,
            Some(hashed.filtered_length),
        ));
        file.sha1 = Some(hashed.sha1);
        self.reverified |= std::mem::take(&mut file.verify);
        self.hashed += 1;
    }

    fn sample(&self) -> Sample {
        let entries = self
            .files
            .iter()
            .map(|(path, file)| {
                let enabled = profile::toggle_state(ResourceKind::Mod, path.as_str())
                    .is_some_and(|state| state.enabled);
                ContentEntry::local(
                    path.as_str(),
                    file.size,
                    file.sha1.clone(),
                    enabled,
                    self.update.clone(),
                )
            })
            .collect();
        Some((entries, self.hashed, self.resolved))
    }

    fn stage_cache(&mut self) -> CacheWrite {
        let rows = self
            .files
            .iter()
            .filter_map(|(path, file)| {
                let stamp = file.stamp?;
                let sha1 = file.sha1.clone().filter(|_| !file.verify);
                Some((path.clone(), CacheRow { stamp, sha1 }))
            })
            .collect();
        CacheWrite {
            cache: std::mem::take(&mut self.cache),
            rows,
            reverified: self.reverified,
        }
    }
}

impl CacheWrite {
    fn save_timed(self, instance: &ContentInstance, ticket: EventId) -> Result<(), ContentError> {
        let started = Instant::now();
        let result = self.save(instance);
        timing::record(
            ticket,
            "inventory.cache_save",
            started,
            format_args!("ok={}", result.is_ok()),
        );
        result
    }

    fn save(self, instance: &ContentInstance) -> Result<(), ContentError> {
        let directory = instance.directory();
        let _lock = Document::try_lock_profile(directory).map_err(cache_lock_error)?;
        read_profile(instance)?;
        let written_at = unix_nanos(SystemTime::now())
            .ok_or_else(|| io::Error::other("clock outside content cache range"))?;
        self.cache
            .save(directory, &self.rows, written_at, self.reverified)?;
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

type HashResult = (ContentPath, Option<HashedFile>);

fn spawn_hash(
    pending: &mut JoinSet<HashResult>,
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
        let result = hash(path, &stop).await;
        (content_path, result)
    });
}
