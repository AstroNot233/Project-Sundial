// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Pack file acquisition in the profile root's private staging directory.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::io::{self, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_download_spi::{DEFAULT_CONCURRENCY, DownloadJob, FileDownloader};
use axlauncher_modpack::{Download, InstallPlan};
use axlauncher_network::verify_reader;
use axlauncher_state::{
    MinecraftRoot,
    profile::{Game, Profile, ProfileFolderName},
};
use axlauncher_storage::{AtomicFile, DataDir, open_for_read};
use futures::{StreamExt, stream};

use super::{Cancellation, ManualFilePrompt, ModpackPackState};
use crate::desktop::{
    downloads::{StageKind, TaskStages},
    events::DesktopEvents,
    installation::{MinecraftPackSource, StagedMinecraftPack},
    instances::{DesktopInstances, StagedInstance},
};

pub(super) struct StagedPack {
    plan: InstallPlan,
    stages: TaskStages,
    data: DataDir,
    staging: PackStage,
    remaining: Vec<usize>,
    manual: Vec<ManualFilePrompt>,
    ready: bool,
}

enum PackStage {
    Profile(StagedInstance),
    /// Shared with the thread that prepares Minecraft while pack files download.
    Minecraft(Arc<StagedMinecraftPack>),
}

impl PackStage {
    fn directory(&self) -> &Path {
        match self {
            Self::Profile(stage) => stage.directory(),
            Self::Minecraft(stage) => stage.directory(),
        }
    }

    fn check_path(&self, relative: &str) -> io::Result<()> {
        match self {
            Self::Profile(_) => Ok(()),
            Self::Minecraft(stage) => stage.check_pack_path(relative),
        }
    }
}

impl StagedPack {
    pub(super) fn new(
        plan: InstallPlan,
        data: &DataDir,
        events: &DesktopEvents,
        minecraft: Option<(&MinecraftRoot, &str, MinecraftPackSource)>,
        stages: TaskStages,
    ) -> Result<Self, String> {
        let remaining = (0..plan.downloads().len()).collect();
        let staging = match minecraft {
            Some((root, name, source)) => PackStage::Minecraft(Arc::new(StagedMinecraftPack::new(
                data, root, name, source,
            )?)),
            None => PackStage::Profile(
                DesktopInstances::new(data.clone(), events)
                    .stage()
                    .map_err(|error| error.to_string())?,
            ),
        };
        for file in plan.downloads() {
            staging
                .check_path(file.path())
                .map_err(|error| error.to_string())?;
        }
        Ok(Self {
            plan,
            stages,
            data: data.clone(),
            staging,
            remaining,
            manual: Vec::new(),
            ready: false,
        })
    }

    pub(super) fn skip_manual_files(&mut self) {
        self.manual.clear();
        self.stages.stage(StageKind::ManualFiles).skip();
    }

    pub(super) fn is_ready(&self) -> bool {
        self.ready
    }

    pub(super) fn manual_files(&self) -> Vec<ManualFilePrompt> {
        self.manual.clone()
    }

    pub(super) fn prepare(
        &mut self,
        local: &BTreeMap<String, PathBuf>,
        concurrency: usize,
        cancellation: &Cancellation,
        report: &impl Fn(ModpackPackState),
    ) -> Result<(), String> {
        let result = self.prepare_files(local, concurrency, cancellation, report);
        if result.is_err() && !cancellation.is_cancelled() {
            report(ModpackPackState::Failed);
        }
        result
    }

    fn prepare_files(
        &mut self,
        local: &BTreeMap<String, PathBuf>,
        concurrency: usize,
        cancellation: &Cancellation,
        report: &impl Fn(ModpackPackState),
    ) -> Result<(), String> {
        let needed_manual = !self.manual.is_empty();
        if needed_manual {
            report(ModpackPackState::Supplying);
            self.manual = supply_manual_files(
                std::mem::take(&mut self.manual),
                &self.plan,
                self.staging.directory(),
                local,
            );
        }
        if !self.remaining.is_empty() {
            let stage = self.stages.stage(StageKind::PackFiles);
            stage.start();
            stage.set_expected(self.plan.downloads().len(), 0);
            let downloads = stage.pack_downloader(&self.data, self.plan.download_origins());
            let _lease = downloads.hold();
            super::super::on_worker(download_remaining(
                self,
                &downloads,
                concurrency,
                cancellation,
                report,
            ))
            .map_err(|error| error.to_string())??;
            stage.done();
        }
        if cancellation.is_cancelled() {
            return Err("Modpack installation cancelled.".to_owned());
        }
        if !self.manual.is_empty() {
            let stage = self.stages.stage(StageKind::ManualFiles);
            stage.start();
            stage.set_expected(self.manual.len(), 0);
            report(ModpackPackState::ManualFiles);
            return Ok(());
        }
        if needed_manual {
            self.stages.stage(StageKind::ManualFiles).done();
        }
        self.finish_pack(report)
    }

    fn finish_pack(&mut self, report: &impl Fn(ModpackPackState)) -> Result<(), String> {
        if !self.ready {
            let stage = self.stages.stage(StageKind::Overrides);
            stage.start();
            report(ModpackPackState::Copying);
            self.write_bundled()?;
            stage.done();
            self.ready = true;
        }
        report(ModpackPackState::Ready);
        Ok(())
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
        match &self.staging {
            PackStage::Minecraft(stage) => Some(Arc::clone(stage)),
            PackStage::Profile(_) => None,
        }
    }

    pub(super) fn into_minecraft(self) -> Result<StagedMinecraftPack, String> {
        let PackStage::Minecraft(stage) = self.staging else {
            return Err("Expected a Minecraft pack stage.".into());
        };
        Arc::into_inner(stage)
            .ok_or_else(|| "Minecraft preparation is still using the pack stage.".to_owned())
    }

    #[cfg(test)]
    pub(super) fn staging_directory(&self) -> &Path {
        self.staging.directory()
    }

    pub(super) fn publish(
        &self,
        game: &Game,
        version: &str,
        folder: &ProfileFolderName,
    ) -> Result<PathBuf, String> {
        let profile = Profile::new(self.plan.name(), Some(game.clone()));
        let PackStage::Profile(stage) = &self.staging else {
            return Err("Expected an Axolotl workspace stage.".into());
        };
        stage
            .publish_named(profile, version, folder)
            .map_err(|error| error.to_string())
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
    let limit = if concurrency == 0 {
        DEFAULT_CONCURRENCY
    } else {
        concurrency
    };
    let directory = pack.staging.directory();
    let files = pack.plan.downloads();
    let size = |index: usize| files[index].size_hint().unwrap_or(0);
    remaining.sort_by_key(|&index| Reverse(size(index)));
    let total_bytes = remaining
        .iter()
        .copied()
        .map(size)
        .fold(0u64, u64::saturating_add);
    let mut jobs =
        stream::iter(remaining.into_iter().map(|index| async move {
            (index, acquire(downloader, directory, &files[index]).await)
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
    loop {
        let next = tokio::select! {
            biased;
            () = cancellation.cancelled() => {
                return Err("Modpack installation cancelled.".to_owned());
            }
            next = jobs.next() => next,
        };
        let Some((index, result)) = next else {
            break;
        };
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

fn supply_manual_files(
    files: Vec<ManualFilePrompt>,
    plan: &InstallPlan,
    directory: &Path,
    local: &BTreeMap<String, PathBuf>,
) -> Vec<ManualFilePrompt> {
    files
        .into_iter()
        .filter_map(|file| supply_file(file, plan, directory, local))
        .collect()
}

fn supply_file(
    file: ManualFilePrompt,
    plan: &InstallPlan,
    directory: &Path,
    local: &BTreeMap<String, PathBuf>,
) -> Option<ManualFilePrompt> {
    let Some(source) = local.get(file.path()) else {
        return Some(file);
    };
    let Some(download) = plan
        .downloads()
        .iter()
        .find(|download| download.path() == file.path())
    else {
        return Some(ManualFilePrompt {
            reason: Some("The selected file is not part of this modpack plan.".to_owned()),
            ..file
        });
    };
    match copy_verified(source, &directory.join(file.path()), download) {
        Ok(()) => None,
        Err(error) => Some(ManualFilePrompt {
            reason: Some(error.to_string()),
            ..file
        }),
    }
}

fn offer_manual(
    file: &Download,
    reason: Option<String>,
) -> Result<Option<ManualFilePrompt>, String> {
    let Some(url) = file.manual_url() else {
        return Err(format!(
            "{}: {}",
            file.path(),
            reason.as_deref().unwrap_or("no download source")
        ));
    };
    Ok(Some(ManualFilePrompt {
        path: file.path().into(),
        url: url.into(),
        reason,
    }))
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

fn copy_verified(source: &Path, destination: &Path, download: &Download) -> io::Result<()> {
    let mut source = open_for_read(source)?;
    if !source.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "select a regular file",
        ));
    }
    let mut staged = AtomicFile::new(destination)?;
    io::copy(&mut source, staged.file())?;
    let file = staged.rewind()?;
    if let Some(expected) = download.sha1()
        && !verify_reader(&mut *file, expected)?
    {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "SHA-1 mismatch"));
    }
    file.rewind()?;
    download.verify(file)?;
    staged.commit(destination)
}

#[cfg(test)]
use zip as test_zip;

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/modpacks/acquisition.rs"]
mod tests;
