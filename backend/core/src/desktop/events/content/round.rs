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
use axlauncher_storage::DataDir;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::{
    ContentEntry, ContentError, ContentInstance, ContentStage, RefreshMode, RefreshOutcome,
    RemoteCoverage, adapters, listing::local_update_state,
};

const SAMPLE_INTERVAL: Duration = Duration::from_millis(250);
const INDEXED_KINDS: [ResourceKind; 4] = [
    ResourceKind::Mod,
    ResourceKind::ResourcePack,
    ResourceKind::ShaderPack,
    ResourceKind::DataPack,
];

type Sample = (usize, usize, usize);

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
    publish(ContentStage::Scanning, (0, 0, 0));
    match refresh(data, instance, stop, Request::Refresh(mode), &mut publish).await {
        Ok(_) if stop.is_cancelled() => RefreshOutcome::Canceled,
        Ok((coverage, _)) => RefreshOutcome::Completed(coverage),
        Err(error) => RefreshOutcome::Failed(error.into()),
    }
}

async fn refresh(
    data: &DataDir,
    instance: &ContentInstance,
    stop: &CancellationToken,
    request: Request,
    publish: &mut (impl FnMut(ContentStage, Sample) + Send),
) -> Result<(RemoteCoverage, Round), ContentError> {
    let target = instance.clone();
    let (mut round, queue) = tokio::task::spawn_blocking(move || Round::scan(&target))
        .await
        .map_err(|_| ContentError::Runtime)??;
    publish(ContentStage::Hashing, round.sample());
    let (send_hash, hashes) = mpsc::unbounded_channel();
    let (send_progress, mut progress) = mpsc::unbounded_channel();
    let preview = matches!(&request, Request::Preview(_));
    let remote = request.start_remote(data, hashes, send_progress, round.target(), stop);
    let mut work = HashWork {
        stop,
        send: send_hash,
        progress: &mut progress,
        preview,
    };
    round.send_cached(instance.game_directory(), &work);
    round
        .hash(instance.game_directory(), queue, &mut work, publish)
        .await?;
    drop(work);
    while let Some(sample) = progress.recv().await {
        round.publish_resolved(sample, publish);
    }
    let coverage = match remote {
        Some(remote) => remote.await.unwrap_or(RemoteCoverage::Offline),
        None => RemoteCoverage::Offline,
    };
    if stop.is_cancelled() {
        return Ok((coverage, round));
    }
    let cache = round.stage_cache();
    let (instance, stop) = (instance.clone(), stop.clone());
    tokio::task::spawn_blocking(move || {
        if stop.is_cancelled() {
            return Ok(());
        }
        cache.save(&instance)
    })
    .await
    .map_err(|_| ContentError::Runtime)??;
    publish(ContentStage::Finishing, round.sample());
    Ok((coverage, round))
}

struct HashWork<'a> {
    stop: &'a CancellationToken,
    send: mpsc::UnboundedSender<LocalHash>,
    progress: &'a mut mpsc::UnboundedReceiver<ResolveProgress>,
    preview: bool,
}

impl HashWork<'_> {
    fn submit(&self, hash: LocalHash) {
        if (!self.preview || hash.is_mod()) && self.send.send(hash).is_err() {
            tracing::trace!("content catalog receiver closed");
        }
    }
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

/// Validates only one batch from an existing inventory, without scanning the instance.
pub(super) fn cached_hashes(
    instance: &ContentInstance,
    offset: usize,
    limit: usize,
) -> Result<(Option<Target>, Vec<LocalHash>, bool), ContentError> {
    let target = instance.target()?;
    let directory = instance.game_directory();
    let cache = instance.read_cache()?;
    let mut entries = super::listing::cached_content(&cache)
        .filter(|(_, row, _, _)| row.sha1.is_some())
        .skip(offset);
    let files = entries
        .by_ref()
        .take(limit)
        .filter_map(|(path, _, kind, enabled)| {
            let file = profile::content_file_location(directory, Some(path.as_str())).ok()?;
            let modified = file.symlink_metadata().ok()?;
            let scan = ScanFile::new(
                path.clone(),
                modified.len(),
                modified.modified().ok().and_then(unix_nanos),
                None,
            );
            scan.cached_hash(&cache)?;
            Some((scan, kind, enabled))
        });
    let (inventory, _) = Inventory::from_scan(&cache, files);
    let hashes = inventory.cached_hashes(directory).collect();
    Ok((target, hashes, entries.next().is_some()))
}

/// Reads a current, hashed inventory for a target-version preview.
pub(super) async fn upgrade_entries(
    data: &DataDir,
    instance: &ContentInstance,
    target: Option<Target>,
) -> Result<(Vec<ContentEntry>, RemoteCoverage), ContentError> {
    let stop = CancellationToken::new();
    let (coverage, round) = refresh(
        data,
        instance,
        &stop,
        Request::Preview(target),
        &mut |_, _| {},
    )
    .await?;
    Ok((round.preview_entries(), coverage))
}

impl Round {
    fn scan(instance: &ContentInstance) -> Result<(Self, Vec<ContentPath>), ContentError> {
        let target = instance.target()?;
        let files = scan_files(instance.game_directory())?;
        let cache = instance.read_cache()?;
        let (inventory, queue) = Inventory::from_scan(&cache, files);
        Ok((
            Self {
                cache,
                inventory,
                target,
                resolved: 0,
            },
            queue,
        ))
    }

    fn target(&self) -> Option<Target> {
        self.target.clone()
    }

    fn preview_entries(&self) -> Vec<ContentEntry> {
        let update = local_update_state(self.target.as_ref());
        self.inventory.entries(&update)
    }

    fn send_cached(&self, directory: &Path, work: &HashWork<'_>) {
        for hash in self.inventory.cached_hashes(directory) {
            work.submit(hash);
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
                    self.record(directory, &path, result, work);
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
        work: &HashWork<'_>,
    ) {
        if let Some(hashed) = hashed {
            work.submit(self.inventory.record_hash(directory, path, hashed));
        }
    }

    fn sample(&self) -> Sample {
        let (files, hashed) = self.inventory.counts();
        (files, hashed, self.resolved)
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
        let written_at = unix_nanos(SystemTime::now())
            .ok_or_else(|| io::Error::other("clock outside content cache range"))?;
        instance.write_cache(|path| {
            self.cache
                .save(path, &self.rows, written_at, self.reverified)
                .map(|_| ())
        })
    }
}

fn scan_files(directory: &Path) -> io::Result<Vec<(ScanFile, ResourceKind, bool)>> {
    let mut files = Vec::new();
    for kind in INDEXED_KINDS {
        files.extend(
            profile::scan_kind(directory, kind)?
                .into_iter()
                .filter_map(scan_file),
        );
    }
    Ok(files)
}

/// Compares paths and stamps without hashing files on every list open.
pub(super) fn changed_inventory(
    instance: &ContentInstance,
    cache: &Cache,
) -> Result<Option<Vec<super::ContentEntry>>, ContentError> {
    let files = scan_files(instance.game_directory())?;
    let changed = files.len() != cache.entries().count()
        || files.iter().any(|(file, _, _)| !file.matches_cache(cache));
    if !changed {
        return Ok(None);
    }
    let (inventory, _) = Inventory::from_scan(cache, files);
    let target = instance.target()?;
    Ok(Some(
        inventory.entries(&local_update_state(target.as_ref())),
    ))
}

pub(super) fn scan_file(resource: Resource) -> Option<(ScanFile, ResourceKind, bool)> {
    let toggle = profile::toggle_state(resource.kind, &resource.relative_path)?;
    let counterpart = ContentPath::new(toggle.counterpart).ok();
    let scan = ScanFile::new(
        ContentPath::new(resource.relative_path).ok()?,
        resource.size_bytes?,
        resource.modified.and_then(unix_nanos),
        counterpart,
    );
    Some((scan, resource.kind, toggle.enabled))
}
