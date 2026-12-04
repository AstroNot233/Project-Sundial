// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Pack file acquisition in the profile root's private staging directory.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::io::{self, Seek};
use std::path::{Path, PathBuf};

use axlauncher_download_spi::{DEFAULT_CONCURRENCY, DownloadJob, FileDownloader};
use axlauncher_modpack::{Download, InstallPlan};
use axlauncher_network::verify_reader;
use axlauncher_scheduler_backend::{Cancellation, SchedulerError};
use axlauncher_state::profile::{Game, Profile, ProfileFolderName};
use axlauncher_storage::{AtomicFile, DataDir, DataPath, open_for_read};
use futures::{StreamExt, stream};

use super::{ManualFilePrompt, ModpackPackState, blocking};
use crate::desktop::{downloads, instances::DesktopInstances};

mod staging;
use staging::Staging;

pub(super) struct StagedPack {
    plan: InstallPlan,
    downloads: downloads::Downloads,
    staging: Staging,
    remaining: Vec<usize>,
    manual: Vec<ManualFilePrompt>,
    ready: bool,
}

impl StagedPack {
    pub(super) fn new(plan: InstallPlan, data: &DataDir) -> Result<Self, String> {
        let remaining = (0..plan.downloads().len()).collect();
        let downloads = downloads::for_pack(data.clone(), plan.download_origins());
        Ok(Self {
            plan,
            downloads,
            staging: Staging::new(data.path(DataPath::Profiles))
                .map_err(|error| error.to_string())?,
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
        report(ModpackPackState::Supplying);
        blocking(move || {
            self.manual = supply_manual_files(
                std::mem::take(&mut self.manual),
                &self.plan,
                self.staging.directory(),
                &local,
            );
            self
        })
        .await
    }

    async fn acquire_downloads(
        mut self,
        concurrency: usize,
        cancellation: Cancellation,
        report: impl Fn(ModpackPackState) + Send + 'static,
    ) -> Result<(Self, Option<String>), SchedulerError> {
        let transfers = TransferScope(Cancellation::default());
        let signal = transfers.0.clone();
        let run = move || {
            let downloads = self.downloads.clone();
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
        tokio::select! {
            result = &mut work => result,
            () = cancellation.cancelled() => {
                transfers.0.cancel();
                work.await
            }
        }
    }

    async fn prepare_bundled(
        mut self,
        report: &(impl Fn(ModpackPackState) + Sync),
    ) -> Result<(Self, Option<String>), SchedulerError> {
        if self.ready {
            report(ModpackPackState::Ready);
            return Ok((self, None));
        }
        report(ModpackPackState::Copying);
        let write = move || {
            let result = self.write_bundled();
            self.ready = result.is_ok();
            (self, result.err())
        };
        let (pack, error) = blocking(write).await?;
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

    #[cfg(test)]
    pub(super) fn staging_directory(&self) -> &Path {
        self.staging.directory()
    }

    pub(super) fn publish(
        &self,
        instances: &DesktopInstances,
        game: &Game,
        version: &str,
        folder: &ProfileFolderName,
        cause: &axlauncher_event::EventMetadata,
    ) -> Result<PathBuf, String> {
        let profile = Profile::new(self.plan.name(), Some(game.clone()));
        let stage = self.staging.profile()?;
        instances
            .publish_staged(stage, profile, version, folder, Some(cause))
            .map_err(|error| error.to_string())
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
        batch: true,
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
