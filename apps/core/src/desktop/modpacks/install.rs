// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use axlauncher_event::EventMetadata;
use axlauncher_install::prepare::Progress;
use axlauncher_modpack::InstallPlan;
use axlauncher_scheduler_backend::{CommandContext, SchedulerError};
use axlauncher_state::MinecraftRoot;
use axlauncher_state::profile::{Game, ProfileFolderName};
use axlauncher_storage::{DataDir, DataPath};
use futures::future::BoxFuture;

use super::acquisition::StagedPack;
use super::{
    ModpackGameStage, ModpackGameState, ModpackInstallError, ModpackPackState,
    ModpackProgressEvent, blocking,
};
use crate::desktop::installation::{
    InstallCancellation, InstallTarget, MinecraftPackSource, StagedMinecraftPack, prepare_shared,
};
use crate::desktop::settings::DownloadOptions;

pub(super) struct PendingInstall {
    pub(super) pack: StagedPack,
    pub(super) data: DataDir,
    pub(super) game: Game,
    pub(super) version: Option<String>,
    pub(super) native_name: Option<ProfileFolderName>,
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
    ) -> Result<Self, ModpackInstallError> {
        let mut game = Game::new(plan.game().minecraft());
        if let Some((kind, version)) = plan.game().loader() {
            game = game.with_loader(kind.as_str(), Some(version.to_owned()));
        }
        blocking(move || create_pending(data, folder, game, plan, minecraft)).await?
    }

    pub(super) async fn prepare(
        self,
        folder: ProfileFolderName,
        options: DownloadOptions,
        local: BTreeMap<String, PathBuf>,
        metadata: EventMetadata,
        context: CommandContext<ModpackProgressEvent>,
        run_game: PrepareGame,
    ) -> Result<PreparedInstall, ModpackInstallError> {
        if let Some(error) = self.folder_error(&folder).await? {
            return Ok(PreparedInstall {
                pending: self,
                folder,
                error: Some(error),
            });
        }
        if context.cancellation().is_cancelled() {
            return Err(SchedulerError::Cancelled.into());
        }
        let cancellation = context.cancellation().clone();
        let progress = ProgressReporter::new(context);
        let Self {
            pack,
            data,
            game,
            version,
            native_name,
        } = self;
        let minecraft = pack.minecraft_stage();
        let pack_progress = progress.clone();
        let report_pack = move |state| pack_progress.update(|sample| sample.pack = state);
        let files = pack.prepare(
            local,
            options.concurrency(),
            cancellation,
            report_pack.clone(),
        );
        let game_version = resolve_game(
            version,
            data.clone(),
            &game,
            options,
            (minecraft, metadata),
            progress.clone(),
            run_game,
        );
        let (files, game_version) = tokio::join!(files, game_version);
        let (pack, pack_error) = files?;
        let (version, error) = preparation_result(game_version, pack_error);
        if error.is_none() && version.is_some() && pack.is_ready() {
            report_pack(ModpackPackState::Publishing);
        }
        Ok(PreparedInstall {
            pending: Self {
                pack,
                data,
                game,
                version,
                native_name,
            },
            folder,
            error,
        })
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

fn create_pending(
    data: DataDir,
    folder: ProfileFolderName,
    game: Game,
    plan: InstallPlan,
    minecraft: Option<(MinecraftRoot, String, MinecraftPackSource)>,
) -> Result<PendingInstall, ModpackInstallError> {
    if minecraft.is_none() {
        folder.check_available(data.path(DataPath::Profiles))?;
    }
    let native_name = minecraft.is_some().then_some(folder);
    let pack = StagedPack::new(plan, &data, minecraft).map_err(ModpackInstallError::Preparation)?;
    Ok(PendingInstall {
        pack,
        data,
        game,
        version: None,
        native_name,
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

#[derive(Clone)]
pub(super) struct ProgressReporter {
    context: CommandContext<ModpackProgressEvent>,
    latest: Arc<Mutex<ModpackProgressEvent>>,
}

impl ProgressReporter {
    fn new(context: CommandContext<ModpackProgressEvent>) -> Self {
        Self {
            context,
            latest: Arc::default(),
        }
    }

    async fn cancelled(&self) {
        self.context.cancellation().cancelled().await;
    }

    fn update(&self, change: impl FnOnce(&mut ModpackProgressEvent)) {
        let mut sample = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        let previous = *sample;
        change(&mut sample);
        if previous != *sample {
            self.context.report(*sample);
        }
    }

    pub(super) fn game(&self, progress: Progress) {
        if let Progress::Downloading { processed, total } = progress
            && processed != total
            && !processed.is_multiple_of((total / 100).max(1))
        {
            return;
        }
        self.update(|sample| {
            sample.game = ModpackGameState::Preparing(ModpackGameStage::from(progress))
        });
    }
}

pub(super) type PrepareGame = fn(
    DataDir,
    InstallTarget,
    DownloadOptions,
    EventMetadata,
    InstallCancellation,
    Option<Arc<StagedMinecraftPack>>,
    ProgressReporter,
) -> BoxFuture<'static, Result<String, String>>;

async fn resolve_game(
    version: Option<String>,
    data: DataDir,
    game: &Game,
    options: DownloadOptions,
    stage: (Option<Arc<StagedMinecraftPack>>, EventMetadata),
    progress: ProgressReporter,
    run_game: PrepareGame,
) -> Result<String, String> {
    let (minecraft, metadata) = stage;
    let result = match (version, InstallTarget::for_game(game)) {
        (Some(version), _) => Ok(version),
        (None, Some(target)) => {
            let signal = InstallCancellation::default();
            let guard = CancelWorker(signal.clone());
            let operation = run_game(
                data,
                target,
                options,
                metadata,
                signal,
                minecraft,
                progress.clone(),
            );
            tokio::pin!(operation);
            tokio::select! {
                biased;
                () = progress.cancelled() => {
                    guard.0.cancel();
                    operation.await
                }
                result = &mut operation => result,
            }
        }
        (None, None) => Err("No supported installer for this game.".to_owned()),
    };
    let state = if result.is_ok() {
        ModpackGameState::Ready
    } else {
        ModpackGameState::Failed
    };
    progress.update(|sample| sample.game = state);
    result
}

struct CancelWorker(InstallCancellation);

impl Drop for CancelWorker {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

pub(super) fn prepare_game(
    data: DataDir,
    target: InstallTarget,
    options: DownloadOptions,
    metadata: EventMetadata,
    signal: InstallCancellation,
    minecraft: Option<Arc<StagedMinecraftPack>>,
    progress: ProgressReporter,
) -> BoxFuture<'static, Result<String, String>> {
    let report = move |stage| progress.game(stage);
    let run = move || {
        prepare_shared(
            &data,
            target,
            options,
            &metadata,
            signal,
            minecraft.as_deref(),
            report,
        )
    };
    Box::pin(async move { blocking(run).await.map_err(|error| error.to_string())? })
}
