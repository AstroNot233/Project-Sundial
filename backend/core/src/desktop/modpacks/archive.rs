// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{path::Path, time::Duration};

use axlauncher_domain::content::Platform;
use axlauncher_modpack::{ModpackPlugin, Pack, PackSource};
use axlauncher_scheduler_backend::{CommandContext, SchedulerError};
use axlauncher_storage::{DataDir, ScratchSpace};
use tempfile::TempDir;

pub(super) mod catalog;
use super::{ModpackInstallError, ModpackPackState, ModpackProgressEvent, blocking};
use crate::desktop::downloads::{StageKind, TaskOwner};
use catalog::ArchiveSource;

pub(super) struct CatalogInstall {
    pub(super) link: axlauncher_domain::pack::PackLink,
    pub(super) archive: PackArchive,
}

/// The inspected pack drops before its private download directory is removed.
pub(super) struct PackArchive {
    pack: Pack,
    _scratch: Scratch,
}

impl PackArchive {
    pub(super) fn pack(&self) -> &Pack {
        &self.pack
    }

    #[cfg(test)]
    pub(super) fn inspect_saved(
        directory: TempDir,
        name: &str,
        platform: Platform,
    ) -> Result<Self, ModpackInstallError> {
        let path = directory.path().join(name);
        inspect(Scratch::new(directory), &path, Some(platform))
    }
}

pub(super) fn acquire<'a>(
    data: &'a DataDir,
    source: &'a ArchiveSource,
    owner: &'a TaskOwner,
    context: &'a CommandContext<ModpackProgressEvent>,
) -> futures::future::BoxFuture<'a, Result<PackArchive, ModpackInstallError>> {
    Box::pin(async move {
        let platform = source.link.project.platform();
        let scratch_root = data.clone();
        let scratch =
            blocking(move || scratch_root.scratch(ScratchSpace::Task).map(Scratch::new)).await??;
        let destination = scratch.path()?.join(&source.link.file_name);
        fetch(data, source, owner, context, &destination).await?;
        blocking(move || inspect(scratch, &destination, platform)).await?
    })
}

fn fetch<'a>(
    data: &'a DataDir,
    source: &'a ArchiveSource,
    owner: &'a TaskOwner,
    context: &'a CommandContext<ModpackProgressEvent>,
    destination: &'a Path,
) -> futures::future::BoxFuture<'a, Result<(), ModpackInstallError>> {
    Box::pin(async move {
        let stage = owner.stages().stage(StageKind::PackArchive);
        let signal = owner.cancellation();
        stage.set_expected(1, source.file.size);
        context.report(fetching(owner, 0, source.file.size));
        let client = stage
            .pack_downloader(data, source.file.origins)
            .with_cancellation(signal.clone());
        let _lease = client.hold();
        let operation = source.file.download(&client, destination);
        tokio::pin!(operation);
        let mut sampling = tokio::time::interval(Duration::from_millis(150));
        let result = loop {
            tokio::select! {
                biased;
                () = context.cancellation().cancelled() => {
                    signal.cancel();
                    break operation.await;
                }
                result = &mut operation => break result,
                _ = sampling.tick() => context.report(fetching(owner, stage.received_bytes(), source.file.size)),
            }
        };
        if signal.is_cancelled() {
            return Err(SchedulerError::Cancelled.into());
        }
        result.map_err(|error| ModpackInstallError::Preparation(error.to_string()))
    })
}

fn fetching(owner: &TaskOwner, done_bytes: u64, total_bytes: u64) -> ModpackProgressEvent {
    ModpackProgressEvent {
        task: Some(owner.id()),
        pack: ModpackPackState::Fetching {
            done_bytes,
            total_bytes,
        },
        ..ModpackProgressEvent::default()
    }
}

fn inspect(
    scratch: Scratch,
    path: &Path,
    platform: Option<Platform>,
) -> Result<PackArchive, ModpackInstallError> {
    let pack = ModpackPlugin::builtin()
        .inspect(path)
        .map_err(|error| ModpackInstallError::Preparation(error.to_string()))?;
    if !matches!(
        (platform, pack.source()),
        (Some(Platform::Modrinth), PackSource::Modrinth)
            | (Some(Platform::CurseForge), PackSource::CurseForge)
    ) {
        return Err(ModpackInstallError::Preparation(
            "The archive format does not match its catalog provider.".into(),
        ));
    }
    Ok(PackArchive {
        pack,
        _scratch: scratch,
    })
}

struct Scratch(Option<TempDir>);

impl Scratch {
    fn new(directory: TempDir) -> Self {
        Self(Some(directory))
    }

    fn path(&self) -> std::io::Result<&Path> {
        self.0
            .as_ref()
            .map(TempDir::path)
            .ok_or_else(|| std::io::Error::other("The pack scratch directory is closed."))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let Some(directory) = self.0.take() else {
            return;
        };
        let close = move || close_scratch(directory);
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => drop(runtime.spawn_blocking(close)),
            Err(_) => close(),
        }
    }
}

fn close_scratch(directory: TempDir) {
    if let Err(error) = directory.close() {
        tracing::warn!(%error, "could not close the modpack archive scratch directory");
    }
}
