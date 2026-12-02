// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use axlauncher_content_index::{Cache, CacheRow, ContentPath, ScanFile, Target, unix_nanos};
use axlauncher_instance_content::ResolveProgress;
use axlauncher_instance_content::file_reads::{HashQueue, Inventory, LocalHash};
use axlauncher_state::profile::{self, Resource, ResourceKind};
use axlauncher_storage::{DataDir, Document};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::{
    ContentEntry, ContentError, ContentInstance, ContentStage, RefreshMode, RefreshOutcome,
    RemoteCoverage, UpdateState, adapters,
    listing::{content_target, local_update_state, read_profile},
};

const SAMPLE_INTERVAL: Duration = Duration::from_millis(250);

type Sample = Option<(Vec<ContentEntry>, usize, usize)>;

enum Request {
    Refresh(RefreshMode),
    Preview(Option<Target>),
}

impl Request {
    fn start_remote(
        self,
        data: &DataDir,
        hashes: mpsc::UnboundedReceiver<LocalHash>,
        progress: mpsc::UnboundedSender<ResolveProgress>,
        source_target: Option<Target>,
        stop: &CancellationToken,
    ) -> Option<oneshot::Receiver<RemoteCoverage>> {
        let (mode, target, preview) = match self {
            Self::Refresh(mode) => (mode, source_target, false),
            Self::Preview(target) => (RefreshMode::Normal, Some(target?), true),
        };
        Some(adapters::start_desktop(
            data.clone(),
            hashes,
            progress,
            mode,
            target,
            stop.clone(),
            preview,
        ))
    }
}

struct Round {
    cache: Cache,
    inventory: Inventory,
    update: UpdateState,
    target: Option<Target>,
    resolved: usize,
}

pub(super) async fn run(
    data: &DataDir,
    instance: &ContentInstance,
    stop: &CancellationToken,
    mode: RefreshMode,
    mut publish: impl FnMut(ContentStage, Sample) + Send,
) -> RefreshOutcome {
    publish(ContentStage::Scanning, None);
    match refresh(data, instance, stop, Request::Refresh(mode), &mut publish).await {
        Ok(_) if stop.is_cancelled() => RefreshOutcome::Canceled,
        Ok(coverage) => RefreshOutcome::Completed(coverage),
        Err(error) => RefreshOutcome::Failed(error.into()),
    }
}

async fn refresh(
    data: &DataDir,
    instance: &ContentInstance,
    stop: &CancellationToken,
    request: Request,
    publish: &mut (impl FnMut(ContentStage, Sample) + Send),
) -> Result<RemoteCoverage, ContentError> {
    let target = instance.clone();
    let (mut round, queue) = tokio::task::spawn_blocking(move || Round::scan(&target))
        .await
        .map_err(|_| ContentError::Runtime)??;
    publish(ContentStage::Hashing, round.sample());
    let (send_hash, hashes) = mpsc::unbounded_channel();
    let (send_progress, mut progress) = mpsc::unbounded_channel();
    round.send_cached(instance.directory(), &send_hash);
    let remote = request.start_remote(data, hashes, send_progress, round.target(), stop);
    let mut work = HashWork {
        stop,
        send: send_hash,
        progress: &mut progress,
    };
    round
        .hash(instance.directory(), queue, &mut work, publish)
        .await?;
    drop(work);
    let cache = round.stage_cache();
    let target = instance.clone();
    let save = tokio::task::spawn_blocking(move || cache.save(&target));
    while let Some(sample) = progress.recv().await {
        round.publish_resolved(sample, publish);
    }
    publish(ContentStage::Finishing, round.sample());
    save.await.map_err(|_| ContentError::Runtime)??;
    match remote {
        Some(remote) => Ok(remote.await.unwrap_or(RemoteCoverage::Offline)),
        None => Ok(RemoteCoverage::Offline),
    }
}

struct HashWork<'a> {
    stop: &'a CancellationToken,
    send: mpsc::UnboundedSender<LocalHash>,
    progress: &'a mut mpsc::UnboundedReceiver<ResolveProgress>,
}

struct CacheWrite {
    cache: Cache,
    rows: BTreeMap<ContentPath, CacheRow>,
    reverified: bool,
}

/// Publishes current paths and stamps after a mutation, before remote resolution.
pub(super) fn sync_inventory(instance: &ContentInstance) -> Result<(), ContentError> {
    let (mut round, _) = Round::scan(instance)?;
    round.stage_cache().save(instance)
}

/// Reads a current, hashed inventory for a target-version preview.
pub(super) async fn upgrade_entries(
    data: &DataDir,
    instance: &ContentInstance,
    target: Option<Target>,
) -> Result<(Vec<ContentEntry>, RemoteCoverage), ContentError> {
    let mut entries = Vec::new();
    let stop = CancellationToken::new();
    let coverage = refresh(
        data,
        instance,
        &stop,
        Request::Preview(target),
        &mut |_, sample| {
            if let Some((sample, _, _)) = sample {
                entries = sample;
            }
        },
    )
    .await?;
    Ok((entries, coverage))
}

impl Round {
    fn scan(instance: &ContentInstance) -> Result<(Self, Vec<ContentPath>), ContentError> {
        let profile = read_profile(instance)?;
        let resources = profile::scan_kind(instance.directory(), ResourceKind::Mod)?;
        let cache = Cache::read(instance.directory())?;
        let (inventory, queue) =
            Inventory::from_scan(&cache, resources.into_iter().filter_map(scan_file));
        let target = content_target(&profile);
        let update = local_update_state(target.as_ref());
        Ok((
            Self {
                cache,
                inventory,
                update,
                target,
                resolved: 0,
            },
            queue,
        ))
    }

    fn target(&self) -> Option<Target> {
        self.target.clone()
    }

    fn send_cached(&self, directory: &Path, send: &mpsc::UnboundedSender<LocalHash>) {
        for hash in self.inventory.cached_hashes(directory) {
            let _ = send.send(hash);
        }
    }

    async fn hash(
        &mut self,
        directory: &Path,
        queue: Vec<ContentPath>,
        work: &mut HashWork<'_>,
        publish: &mut (impl FnMut(ContentStage, Sample) + Send),
    ) -> Result<(), ContentError> {
        let mut hashes = HashQueue::new(directory, queue, work.stop);
        let mut last_sample = Instant::now();
        loop {
            tokio::select! {
                Some(sample) = work.progress.recv() => self.publish_resolved(sample, publish),
                result = hashes.next() => {
                    let Some(result) = result else { break };
                    let (path, result) = result.map_err(|_| ContentError::Runtime)?;
                    self.record(directory, &path, result, &work.send);
                    self.sample_if_due(&mut last_sample, publish);
                }
            }
        }
        Ok(())
    }

    fn publish_resolved(
        &mut self,
        progress: ResolveProgress,
        publish: &mut impl FnMut(ContentStage, Sample),
    ) {
        if let ResolveProgress::LookupsProcessed(count) = progress {
            self.resolved += count;
        }
        publish(ContentStage::Resolving, self.sample());
    }

    fn sample_if_due(&self, last: &mut Instant, publish: &mut impl FnMut(ContentStage, Sample)) {
        if last.elapsed() >= SAMPLE_INTERVAL {
            publish(ContentStage::Hashing, self.sample());
            *last = Instant::now();
        }
    }

    fn record(
        &mut self,
        directory: &Path,
        path: &ContentPath,
        hashed: Option<axlauncher_content_index::HashedFile>,
        send: &mpsc::UnboundedSender<LocalHash>,
    ) {
        if let Some(hashed) = hashed {
            let _ = send.send(self.inventory.record_hash(directory, path, hashed));
        }
    }

    fn sample(&self) -> Sample {
        let (entries, hashed) = self.inventory.sample(&self.update);
        Some((entries, hashed, self.resolved))
    }

    fn stage_cache(&mut self) -> CacheWrite {
        let (rows, reverified) = self.inventory.cache_rows();
        CacheWrite {
            cache: std::mem::take(&mut self.cache),
            rows,
            reverified,
        }
    }
}

impl CacheWrite {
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
        _ => error.into(),
    }
}

fn scan_file(resource: Resource) -> Option<(ScanFile, bool)> {
    let toggle = profile::toggle_state(ResourceKind::Mod, &resource.relative_path)?;
    let counterpart = ContentPath::new(toggle.counterpart).ok();
    let scan = ScanFile::new(
        ContentPath::new(resource.relative_path).ok()?,
        resource.size_bytes?,
        resource.modified.and_then(unix_nanos),
        counterpart,
    );
    Some((scan, toggle.enabled))
}
