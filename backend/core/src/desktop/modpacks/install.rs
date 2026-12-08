// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::path::PathBuf;

use axlauncher_domain::pack::PackLink;
use axlauncher_event::EventMetadata;
use axlauncher_modpack::InstallPlan;
use axlauncher_scheduler_backend::{CommandContext, SchedulerError};
use axlauncher_state::MinecraftRoot;
use axlauncher_state::profile::{Game, ProfileFolderName};
use axlauncher_storage::{DataDir, DataPath};

use super::acquisition::StagedPack;
use super::archive::PackArchive;
use super::options::CatalogInstall;
use super::{
    ManualFilePrompt, ModpackInstallError, ModpackPackState, ModpackProgressEvent, blocking,
};
use crate::desktop::downloads::{DownloadCenter, DownloadTaskKind, StageKind, TaskId, TaskOwner};
use crate::desktop::installation::{GAME_STAGES, InstallCancellation};
use crate::desktop::settings::DownloadOptions;
use crate::desktop::workspace_relocation::lock_active_workspace;

pub(super) mod game;
mod publication;
use game::{PrepareGame, ProgressReporter, resolve_game};
pub(super) use publication::Publication;

pub(super) struct PendingInstall {
    owner: TaskOwner,
    pack: StagedPack,
    link: Option<PackLink>,
    archive: Option<PackArchive>,
    data: DataDir,
    game: Game,
    version: Option<String>,
    native_name: Option<ProfileFolderName>,
    game_attempted: bool,
    workspace: Option<std::fs::File>,
    upgrade: Option<Box<super::upgrade::AcceptedUpgrade>>,
}

pub(super) struct PreparedInstall {
    pub(super) pending: PendingInstall,
    pub(super) folder: ProfileFolderName,
    pub(super) error: Option<String>,
}

impl PendingInstall {
    pub(super) async fn new(
        data: DataDir,
        folder: ProfileFolderName,
        plan: InstallPlan,
        minecraft: Option<(MinecraftRoot, String)>,
        owner: TaskOwner,
    ) -> Result<Self, ModpackInstallError> {
        blocking(move || create_pending(data, folder, plan, minecraft, owner, None)).await?
    }

    pub(super) async fn new_upgrade(
        data: DataDir,
        folder: ProfileFolderName,
        plan: InstallPlan,
        owner: TaskOwner,
        upgrade: super::upgrade::AcceptedUpgrade,
    ) -> Result<Self, ModpackInstallError> {
        blocking(move || {
            create_pending(
                data,
                folder,
                plan,
                upgrade.native(),
                owner,
                Some(Box::new(upgrade)),
            )
        })
        .await?
    }

    pub(super) fn resume(&mut self, skip_manual: bool) {
        self.owner.resume();
        if skip_manual {
            self.pack.skip_manual_files();
        }
    }

    pub(super) fn identity(&self) -> (TaskId, bool) {
        (self.owner.id(), self.native_name.is_some())
    }

    pub(super) fn task_cancellation(&self) -> InstallCancellation {
        self.owner.cancellation()
    }

    pub(super) fn is_upgrade(&self) -> bool {
        self.upgrade.is_some()
    }

    pub(super) fn set_catalog(&mut self, catalog: CatalogInstall) {
        self.link = Some(catalog.link);
        self.archive = Some(catalog.archive);
    }

    pub(super) fn set_link(&mut self, link: Option<PackLink>) {
        self.link = link;
    }

    #[cfg(test)]
    pub(super) fn seed_prepared_game(&mut self, version: &str) -> &std::path::Path {
        self.version = Some(version.into());
        self.pack.staging_directory()
    }

    pub(super) async fn prepare(
        mut self,
        folder: ProfileFolderName,
        options: DownloadOptions,
        local: BTreeMap<String, PathBuf>,
        metadata: EventMetadata,
        context: CommandContext<ModpackProgressEvent>,
        run_game: PrepareGame,
    ) -> Result<PreparedInstall, ModpackInstallError> {
        if self.workspace.is_none() {
            let data = self.data.clone();
            self.workspace = blocking(move || lock_active_workspace(&data))
                .await?
                .map_err(ModpackInstallError::Preparation)?;
        }
        if let Some(error) = self.folder_error(&folder).await? {
            return Ok(PreparedInstall {
                pending: self,
                folder,
                error: Some(error),
            });
        }
        let (pending, error) = self
            .prepare_work(options, local, metadata, context, run_game)
            .await?;
        Ok(PreparedInstall {
            pending,
            folder,
            error,
        })
    }

    async fn prepare_work(
        mut self,
        options: DownloadOptions,
        local: BTreeMap<String, PathBuf>,
        metadata: EventMetadata,
        context: CommandContext<ModpackProgressEvent>,
        run_game: PrepareGame,
    ) -> Result<(Self, Option<String>), ModpackInstallError> {
        let signal = self.owner.cancellation();
        if context.cancellation().is_cancelled() || signal.is_cancelled() {
            signal.cancel();
            return Err(SchedulerError::Cancelled.into());
        }
        let cancellation = context.cancellation().clone();
        let task = self.owner.stages();
        let progress = ProgressReporter::new(context, task.clone());
        let version = self.version.take();
        if version.is_none() && self.game_attempted {
            task.reset_install_stages();
        }
        let minecraft = self.pack.minecraft_stage();
        let pack_progress = progress.clone();
        let report_pack = move |state| pack_progress.update(|sample| sample.pack = state);
        let files = self.pack.prepare(
            local,
            axlauncher_download_spi::DEFAULT_CONCURRENCY,
            signal.clone(),
            report_pack.clone(),
        );
        let (files, game_version) = await_preparation(
            files,
            resolve_game(
                version,
                self.data.clone(),
                &self.game,
                options,
                (minecraft, metadata),
                progress,
                run_game,
            ),
            cancellation,
            &signal,
        )
        .await;
        if signal.is_cancelled() {
            return Err(SchedulerError::Cancelled.into());
        }
        let (pack, pack_error) = files?;
        let (version, error) = preparation_result(game_version, pack_error);
        if error.is_none() && version.is_some() && pack.is_ready() {
            report_pack(ModpackPackState::Publishing);
        }
        self.pack = pack;
        self.version = version;
        self.game_attempted = true;
        Ok((self, error))
    }

    async fn folder_error(
        &self,
        folder: &ProfileFolderName,
    ) -> Result<Option<String>, SchedulerError> {
        if self.is_upgrade() {
            return Ok(None);
        }
        if let Some(name) = &self.native_name {
            return Ok(
                (name != folder).then(|| "The staged Minecraft folder cannot be changed.".into())
            );
        }
        let profile_root = self.data.path(DataPath::Profiles).to_path_buf();
        let name = folder.clone();
        blocking(move || {
            name.check_available(&profile_root)
                .err()
                .map(|error| error.to_string())
        })
        .await
    }
}

async fn await_preparation<Files, Game>(
    files: impl Future<Output = Files>,
    game: impl Future<Output = Game>,
    cancellation: axlauncher_scheduler_backend::Cancellation,
    signal: &InstallCancellation,
) -> (Files, Game) {
    let operation = async { tokio::join!(files, game) };
    tokio::pin!(operation);
    tokio::select! {
        biased;
        () = cancellation.cancelled() => {
            signal.cancel();
            operation.await
        }
        result = &mut operation => result,
    }
}

fn create_pending(
    data: DataDir,
    folder: ProfileFolderName,
    plan: InstallPlan,
    minecraft: Option<(MinecraftRoot, String)>,
    owner: TaskOwner,
    upgrade: Option<Box<super::upgrade::AcceptedUpgrade>>,
) -> Result<PendingInstall, ModpackInstallError> {
    let workspace = lock_active_workspace(&data).map_err(ModpackInstallError::Preparation)?;
    if minecraft.is_none() && upgrade.is_none() {
        folder.check_available(data.path(DataPath::Profiles))?;
    }
    let native_name = minecraft.is_some().then_some(folder);
    let game = super::upgrade::game_for(&plan);
    let stage_pack = if upgrade.is_some() {
        StagedPack::upgrade
    } else {
        StagedPack::new
    };
    let pack = stage_pack(plan, &data, minecraft, owner.stages())
        .map_err(ModpackInstallError::Preparation)?;
    Ok(PendingInstall {
        owner,
        pack,
        link: None,
        archive: None,
        data,
        game,
        version: None,
        native_name,
        game_attempted: false,
        workspace,
        upgrade,
    })
}

fn preparation_result(
    game: Result<String, String>,
    pack_error: Option<String>,
) -> (Option<String>, Option<String>) {
    match (game, pack_error) {
        (Ok(version), files) => (Some(version), files),
        (Err(game), Some(files)) => (
            None,
            Some(format!("{files}\nCould not prepare Minecraft. {game}")),
        ),
        (Err(game), None) => (None, Some(format!("Could not prepare Minecraft. {game}"))),
    }
}

pub(super) fn begin_task(
    downloads: &DownloadCenter,
    name: &str,
) -> Result<TaskOwner, ModpackInstallError> {
    begin_pack_task(downloads, name, DownloadTaskKind::Modpack)
}

pub(super) fn begin_pack_task(
    downloads: &DownloadCenter,
    name: &str,
    kind: DownloadTaskKind,
) -> Result<TaskOwner, ModpackInstallError> {
    let mut planned = vec![
        StageKind::PackArchive,
        StageKind::ResolvePack,
        StageKind::PackFiles,
    ];
    planned.extend(GAME_STAGES);
    planned.extend([
        StageKind::ManualFiles,
        StageKind::Overrides,
        StageKind::Publish,
    ]);
    Ok(downloads.begin(kind, name, &planned)?)
}
