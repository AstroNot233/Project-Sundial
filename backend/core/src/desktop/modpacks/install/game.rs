// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Runs game preparation and reports its progress within a modpack task.

use std::sync::{Arc, Mutex, PoisonError};

use axlauncher_event::EventMetadata;
use axlauncher_install::prepare::Progress;
use axlauncher_scheduler_backend::CommandContext;
use axlauncher_state::profile::Game;
use axlauncher_storage::DataDir;
use futures::future::BoxFuture;

use crate::desktop::downloads::TaskStages;
use crate::desktop::installation::{
    InstallCancellation, InstallTarget, Preparation, StagedMinecraftPack, prepare_shared,
};
use crate::desktop::modpacks::{
    ModpackGameStage, ModpackGameState, ModpackProgressEvent, blocking,
};
use crate::desktop::settings::DownloadOptions;

#[derive(Clone)]
pub(in crate::desktop::modpacks) struct ProgressReporter {
    context: CommandContext<ModpackProgressEvent>,
    task: TaskStages,
    latest: Arc<Mutex<ModpackProgressEvent>>,
}

impl ProgressReporter {
    pub(super) fn new(context: CommandContext<ModpackProgressEvent>, task: TaskStages) -> Self {
        let sample = ModpackProgressEvent {
            task: Some(task.id()),
            ..ModpackProgressEvent::default()
        };
        context.report(sample);
        Self {
            context,
            task,
            latest: Arc::new(Mutex::new(sample)),
        }
    }

    fn stages(&self) -> TaskStages {
        self.task.clone()
    }

    fn is_cancelled(&self) -> bool {
        self.task.cancellation().is_cancelled()
    }

    async fn cancelled(&self) {
        self.task.cancellation().cancelled().await;
    }

    pub(super) fn update(&self, change: impl FnOnce(&mut ModpackProgressEvent)) {
        let mut sample = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        let previous = *sample;
        change(&mut sample);
        if previous != *sample {
            self.context.report(*sample);
        }
    }

    pub(in crate::desktop::modpacks) fn game(&self, progress: Progress) {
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

pub(in crate::desktop::modpacks) type PrepareGame =
    fn(
        DataDir,
        InstallTarget,
        DownloadOptions,
        EventMetadata,
        InstallCancellation,
        Option<Arc<StagedMinecraftPack>>,
        ProgressReporter,
    ) -> BoxFuture<'static, Result<String, String>>;

pub(super) async fn resolve_game(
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
    if progress.is_cancelled() {
        return Err("Installation cancelled.".into());
    }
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

pub(in crate::desktop::modpacks) fn prepare_game(
    data: DataDir,
    target: InstallTarget,
    options: DownloadOptions,
    metadata: EventMetadata,
    signal: InstallCancellation,
    minecraft: Option<Arc<StagedMinecraftPack>>,
    progress: ProgressReporter,
) -> BoxFuture<'static, Result<String, String>> {
    let task = progress.stages();
    let report = move |stage| progress.game(stage);
    let run = move || {
        prepare_shared(
            Preparation {
                data: &data,
                target,
                options,
                cause: &metadata,
                cancellation: signal,
                stage: minecraft.as_deref(),
                task: &task,
            },
            report,
        )
    };
    Box::pin(async move { blocking(run).await.map_err(|error| error.to_string())? })
}
