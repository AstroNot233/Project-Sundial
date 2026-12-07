// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::path::PathBuf;

use axlauncher_event::EventMetadata;
use axlauncher_modpack::InstallPlan;
use axlauncher_scheduler_backend::{CommandContext, SchedulerError};
use axlauncher_state::MinecraftRoot;
use axlauncher_state::profile::{Game, ProfileFolderName};
use axlauncher_storage::{DataDir, DataPath};

use super::acquisition::StagedPack;
use super::{
    ManualFilePrompt, ModpackInstallError, ModpackPackState, ModpackProgressEvent,
    ModpackTerminalOutcome, blocking,
};
use crate::desktop::downloads::{
    DownloadCenter, DownloadTaskKind, NeedsAction, StageKind, TaskId, TaskOutcome, TaskOwner,
};
use crate::desktop::installation::{
    GAME_STAGES, InstallCancellation, InstallTarget, MinecraftPackSource, StagedMinecraftPack,
};
use crate::desktop::instances::DesktopInstances;
use crate::desktop::settings::DownloadOptions;
use crate::desktop::workspace_relocation::lock_active_workspace;

pub(super) mod game;
use game::{PrepareGame, ProgressReporter, resolve_game};

pub(super) struct PendingInstall {
    owner: TaskOwner,
    pack: StagedPack,
    data: DataDir,
    game: Game,
    version: Option<String>,
    native_name: Option<ProfileFolderName>,
    game_attempted: bool,
    workspace: Option<std::fs::File>,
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
        minecraft: Option<(MinecraftRoot, String, MinecraftPackSource)>,
        owner: TaskOwner,
    ) -> Result<Self, ModpackInstallError> {
        let mut game = Game::new(plan.game().minecraft());
        if let Some((kind, version)) = plan.game().loader() {
            game = game.with_loader(kind.as_str(), Some(version.to_owned()));
        }
        blocking(move || create_pending(data, folder, game, plan, minecraft, owner)).await?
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
    game: Game,
    plan: InstallPlan,
    minecraft: Option<(MinecraftRoot, String, MinecraftPackSource)>,
    owner: TaskOwner,
) -> Result<PendingInstall, ModpackInstallError> {
    let workspace = lock_active_workspace(&data).map_err(ModpackInstallError::Preparation)?;
    if minecraft.is_none() {
        folder.check_available(data.path(DataPath::Profiles))?;
    }
    let native_name = minecraft.is_some().then_some(folder);
    let pack = StagedPack::new(plan, &data, minecraft, owner.stages())
        .map_err(ModpackInstallError::Preparation)?;
    Ok(PendingInstall {
        owner,
        pack,
        data,
        game,
        version: None,
        native_name,
        game_attempted: false,
        workspace,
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
    let mut planned = vec![StageKind::ResolvePack, StageKind::PackFiles];
    planned.extend(GAME_STAGES);
    planned.extend([
        StageKind::ManualFiles,
        StageKind::Overrides,
        StageKind::Publish,
    ]);
    Ok(downloads.begin(DownloadTaskKind::Modpack, name, &planned)?)
}

pub(super) enum Publication {
    Settled(ModpackTerminalOutcome),
    NeedsFiles {
        pending: Box<PendingInstall>,
        manual_files: Vec<ManualFilePrompt>,
        error: Option<String>,
    },
}

impl PreparedInstall {
    pub(super) fn publish(
        self,
        bind_instances: impl FnOnce(DataDir) -> DesktopInstances,
        native_publisher: impl FnOnce(
            StagedMinecraftPack,
            &DataDir,
            &InstallTarget,
        ) -> Result<(), String>,
        metadata: &EventMetadata,
    ) -> Publication {
        let Self {
            pending,
            folder,
            error,
        } = self;
        let task = pending.owner.stages();
        if task.cancellation().is_cancelled() {
            return pending.cancel();
        }
        let (None, true, Some(version)) = (&error, pending.pack.is_ready(), &pending.version)
        else {
            return pending.suspend(error);
        };
        if !task.begin_commit() {
            return pending.cancel();
        }
        task.stage(StageKind::Publish).start();
        if pending.native_name.is_some() {
            return pending.publish_minecraft(native_publisher);
        }
        let instances = bind_instances(pending.data.clone());
        match pending
            .pack
            .publish(&instances, &pending.game, version, &folder, metadata)
        {
            Ok(_) => pending.complete(),
            Err(failure) => {
                task.abort_commit();
                task.reset_stage(StageKind::Publish);
                pending.suspend(Some(failure))
            }
        }
    }
}

impl PendingInstall {
    fn cancel(self) -> Publication {
        self.owner.finish(TaskOutcome::Cancelled);
        Publication::Settled(ModpackTerminalOutcome::Cancelled)
    }

    fn complete(self) -> Publication {
        let root_data_packs = self.pack.has_root_data_packs();
        self.owner.finish(TaskOutcome::Completed);
        Publication::Settled(ModpackTerminalOutcome::Installed { root_data_packs })
    }

    fn suspend(mut self, error: Option<String>) -> Publication {
        let manual_files = self.pack.manual_files();
        let action = if manual_files.is_empty() {
            NeedsAction::Retry
        } else {
            NeedsAction::ManualFiles {
                count: manual_files.len(),
            }
        };
        if !self.owner.needs_action(action) {
            return self.cancel();
        }
        drop(self.workspace.take());
        Publication::NeedsFiles {
            pending: Box::new(self),
            manual_files,
            error,
        }
    }

    fn publish_minecraft(
        self,
        publish: impl FnOnce(StagedMinecraftPack, &DataDir, &InstallTarget) -> Result<(), String>,
    ) -> Publication {
        let root_data_packs = self.pack.has_root_data_packs();
        let published = InstallTarget::for_game(&self.game)
            .ok_or_else(|| "No supported installer for this game.".to_owned())
            .and_then(|target| publish(self.pack.into_minecraft()?, &self.data, &target));
        match published {
            Ok(_) => {
                self.owner.finish(TaskOutcome::Completed);
                Publication::Settled(ModpackTerminalOutcome::Installed { root_data_packs })
            }
            Err(reason) => {
                self.owner.finish(TaskOutcome::Failed);
                Publication::Settled(ModpackTerminalOutcome::Failed { reason })
            }
        }
    }
}
