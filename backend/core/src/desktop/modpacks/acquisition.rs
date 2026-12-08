// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Pack file acquisition in the profile root's private staging directory.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_domain::pack::{PackLink, PackLock};
use axlauncher_download_spi::{DEFAULT_CONCURRENCY, DownloadJob, FileDownloader};
use axlauncher_modpack::{Download, InstallPlan};
use axlauncher_scheduler_backend::SchedulerError;
use axlauncher_state::MinecraftRoot;
use axlauncher_state::profile::{Game, Profile, ProfileFolderName};
use axlauncher_storage::{AtomicFile, DataDir};
use axlauncher_worker::Cancellation;
use futures::{StreamExt, stream};

use super::{ManualFilePrompt, ModpackPackState, blocking};
use crate::desktop::instance_model::InstanceId;
use crate::desktop::{
    downloads::{StageKind, TaskStages},
    installation::StagedMinecraftPack,
    instances::DesktopInstances,
};

mod manual;
mod staging;
use manual::{offer_manual, supply_manual_files};
use staging::Staging;

pub(super) struct StagedPack {
    plan: InstallPlan,
    data: DataDir,
    stages: TaskStages,
    staging: Staging,
    remaining: Vec<usize>,
    manual: Vec<ManualFilePrompt>,
    ready: bool,
}

impl StagedPack {
    pub(super) fn new(
        plan: InstallPlan,
        data: &DataDir,
        minecraft: Option<(MinecraftRoot, String)>,
        stages: TaskStages,
    ) -> Result<Self, String> {
        let remaining = (0..plan.downloads().len()).collect();
        let staging = Staging::new(data, minecraft)?;
        for file in plan.downloads() {
            staging
                .check_path(file.path())
                .map_err(|error| error.to_string())?;
        }
        Ok(Self {
            plan,
            data: data.clone(),
            stages,
            staging,
            remaining,
            manual: Vec::new(),
            ready: false,
        })
    }

    pub(super) fn is_ready(&self) -> bool {
        self.ready
    }

    pub(super) fn manual_files(&self) -> Vec<ManualFilePrompt> {
        self.manual.clone()
    }

    pub(super) fn skip_manual_files(&mut self) {
        self.manual.clear();
        self.stages.stage(StageKind::ManualFiles).skip();
    }

    pub(super) async fn prepare(
        mut self,
        local: BTreeMap<String, PathBuf>,
        concurrency: usize,
        cancellation: Cancellation,
        report: impl Fn(ModpackPackState) + Clone + Send + Sync + 'static,
    ) -> Result<(Self, Option<String>), SchedulerError> {
        self = self.supply(local, &report).await?;
        if cancellation.is_cancelled() {
            return Err(SchedulerError::Cancelled);
        }
        let (pack, error) = if self.remaining.is_empty() {
            (self, None)
        } else {
            let signal = cancellation.clone();
            let report = report.clone();
            self.acquire_downloads(concurrency, signal, report).await?
        };
        if cancellation.is_cancelled() {
            return Err(SchedulerError::Cancelled);
        }
        if error.is_some() {
            report(ModpackPackState::Failed);
            return Ok((pack, error));
        }
        if !pack.manual.is_empty() {
            report(ModpackPackState::ManualFiles);
            return Ok((pack, None));
        }
        pack.prepare_bundled(&report).await
    }

    async fn supply(
        mut self,
        local: BTreeMap<String, PathBuf>,
        report: &(impl Fn(ModpackPackState) + Sync),
    ) -> Result<Self, SchedulerError> {
        if self.manual.is_empty() {
            return Ok(self);
        }
        let stage = self.stages.stage(StageKind::ManualFiles);
        stage.start();
        report(ModpackPackState::Supplying);
        let pack = blocking(move || {
            self.manual = supply_manual_files(
                std::mem::take(&mut self.manual),
                &self.plan,
                self.staging.directory(),
                &local,
            );
            self
        })
        .await?;
        if pack.manual.is_empty() {
            stage.done();
        }
        Ok(pack)
    }

    async fn acquire_downloads(
        mut self,
        concurrency: usize,
        cancellation: Cancellation,
        report: impl Fn(ModpackPackState) + Send + 'static,
    ) -> Result<(Self, Option<String>), SchedulerError> {
        let stage = self.stages.stage(StageKind::PackFiles);
        self.stages.reset_stage(StageKind::PackFiles);
        stage.start();
        let transfers = TransferScope(Cancellation::default());
        let signal = transfers.0.clone();
        let stage_downloader = stage.clone();
        let run = move || {
            let downloads = stage_downloader
                .pack_downloader(&self.data, self.plan.download_origins())
                .with_cancellation(signal.clone());
            let _lease = downloads.hold();
            let transfers =
                download_remaining(&mut self, &downloads, concurrency, &signal, &report);
            let error = crate::desktop::on_worker(transfers)
                .map_err(|error| error.to_string())
                .and_then(|result| result)
                .err();
            (self, error)
        };
        let work = blocking(run);
        tokio::pin!(work);
        let (pack, error) = tokio::select! {
            result = &mut work => result,
            () = cancellation.cancelled() => {
                transfers.0.cancel();
                work.await
            }
        }?;
        if !cancellation.is_cancelled() {
            stage.settle(error.is_none());
        }
        Ok((pack, error))
    }

    async fn prepare_bundled(
        mut self,
        report: &(impl Fn(ModpackPackState) + Sync),
    ) -> Result<(Self, Option<String>), SchedulerError> {
        if self.ready {
            report(ModpackPackState::Ready);
            return Ok((self, None));
        }
        self.stages.reset_stage(StageKind::Overrides);
        let stage = self.stages.stage(StageKind::Overrides);
        stage.start();
        report(ModpackPackState::Copying);
        let write = move || {
            let result = self.write_bundled();
            self.ready = result.is_ok();
            (self, result.err())
        };
        let (pack, error) = blocking(write).await?;
        stage.settle(pack.ready);
        report(if error.is_some() {
            ModpackPackState::Failed
        } else {
            ModpackPackState::Ready
        });
        Ok((pack, error))
    }

    fn write_bundled(&self) -> Result<(), String> {
        self.plan
            .write_bundled_files(|path, input| {
                self.staging.check_path(path)?;
                let destination = self.staging.directory().join(path);
                let mut file = AtomicFile::new(&destination)?;
                io::copy(input, file.file())?;
                file.commit(&destination)
            })
            .map_err(|error| error.to_string())
    }

    pub(super) fn has_root_data_packs(&self) -> bool {
        self.plan.has_root_data_packs()
    }

    pub(super) fn minecraft_stage(&self) -> Option<Arc<StagedMinecraftPack>> {
        self.staging.minecraft()
    }

    pub(super) fn into_minecraft(self) -> Result<StagedMinecraftPack, String> {
        self.staging.into_minecraft()
    }

    pub(super) fn staging_directory(&self) -> &Path {
        self.staging.directory()
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &str> {
        self.plan
            .downloads()
            .iter()
            .map(Download::path)
            .chain(self.plan.bundled_paths())
    }

    pub(super) fn publish(
        &self,
        instances: &DesktopInstances,
        game: &Game,
        version: &str,
        folder: &ProfileFolderName,
        cause: &axlauncher_event::EventMetadata,
        pack: Option<(&PackLink, &PackLock)>,
    ) -> Result<(PathBuf, InstanceId), String> {
        let profile = Profile::new(self.plan.name(), Some(game.clone()));
        let (profile, lock) = match pack {
            Some((link, lock)) => (profile.with_pack(link.clone()), Some(lock)),
            None => (profile, None),
        };
        let instance = InstanceId::from_profile(profile.id())
            .ok_or("The staged profile has an invalid ID.")?;
        let stage = self.staging.profile()?;
        instances
            .publish_staged(stage, profile, version, folder, Some(cause), lock)
            .map(|directory| (directory, instance))
            .map_err(|error| error.to_string())
    }

    pub(super) fn pack_lock(&self, cancellation: &Cancellation) -> Result<PackLock, String> {
        super::lock::build_lock(&self.plan, self.staging.directory(), cancellation)
    }
}

struct TransferScope(Cancellation);

impl Drop for TransferScope {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

async fn download_remaining(
    pack: &mut StagedPack,
    downloader: &impl FileDownloader,
    concurrency: usize,
    cancellation: &Cancellation,
    report: &impl Fn(ModpackPackState),
) -> Result<(), String> {
    let mut remaining = std::mem::take(&mut pack.remaining);
    let total = remaining.len();
    let limit = std::num::NonZeroUsize::new(concurrency)
        .map_or(DEFAULT_CONCURRENCY, std::num::NonZeroUsize::get);
    if cancellation.is_cancelled() {
        return Err("Modpack installation cancelled.".to_owned());
    }
    let directory = pack.staging.directory();
    let files = pack.plan.downloads();
    let size = |index: usize| files[index].size_hint().unwrap_or(0);
    remaining.sort_by_key(|&index| Reverse(size(index)));
    let total_bytes = remaining
        .iter()
        .copied()
        .map(size)
        .fold(0u64, u64::saturating_add);
    let mut jobs = stream::iter(remaining.into_iter().map(|index| async move {
        let result = if cancellation.is_cancelled() {
            Err("Modpack installation cancelled.".to_owned())
        } else {
            acquire(downloader, directory, &files[index]).await
        };
        (index, result)
    }))
    .buffer_unordered(limit);
    let report_progress = |processed, done_bytes| {
        report(ModpackPackState::Downloading {
            processed,
            total,
            done_bytes,
            total_bytes,
        })
    };
    report_progress(0, 0);
    let mut done_bytes = 0u64;
    let mut processed = 0;
    let mut failure = None;
    while let Some((index, result)) = jobs.next().await {
        if cancellation.is_cancelled() {
            continue;
        }
        match result {
            Ok(file) => pack.manual.extend(file),
            Err(error) => {
                pack.remaining.push(index);
                failure.get_or_insert(error);
            }
        }
        processed += 1;
        done_bytes = done_bytes.saturating_add(size(index));
        report_progress(processed, done_bytes);
    }
    if cancellation.is_cancelled() {
        return Err("Modpack installation cancelled.".to_owned());
    }
    failure.map_or(Ok(()), Err)
}

async fn acquire(
    downloader: &impl FileDownloader,
    directory: &Path,
    file: &Download,
) -> Result<Option<ManualFilePrompt>, String> {
    let destination = directory.join(file.path());
    if file.urls().is_empty() {
        return offer_manual(file, None);
    }
    match download(downloader, &destination, file).await {
        Ok(()) => Ok(None),
        Err(error) => offer_manual(file, Some(error)),
    }
}

async fn download(
    downloader: &impl FileDownloader,
    destination: &Path,
    file: &Download,
) -> Result<(), String> {
    let sources: Vec<_> = file.urls().iter().map(String::as_str).collect();
    let job = DownloadJob {
        sources: &sources,
        destination,
        sha1: file.sha1(),
        sha1_alternatives: &[],
        size: file.size_hint(),
        mode: axlauncher_download_spi::DownloadMode::ModpackFile,
    };
    downloader
        .download(job, file.extra_digest())
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
use zip as test_zip;

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/modpacks/acquisition.rs"]
pub(super) mod tests;

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/modpacks/acquisition/download_mode.rs"]
mod mode_tests;
