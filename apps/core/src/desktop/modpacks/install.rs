// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Pack planning, concurrent preparation and staged profile publication.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use axlauncher_modpack::{OptionId, Pack, PlanOptions};
use axlauncher_storage::DataPath;

use super::Cancellation;
use super::acquisition::StagedPack;
use super::observation::Attempt;
use super::state::{Completed, InstallInputs, PendingInstall, RunContext};
use super::types::{ModpackGameState, ModpackPackState};
use crate::desktop::downloads::StageKind;
use crate::desktop::installation::{
    InstallRequest, InstallTarget, MinecraftPackSource, StagedMinecraftPack,
};
use crate::desktop::settings::DownloadOptions;

pub(super) fn install_new(
    context: &RunContext,
    pack: Arc<Pack>,
    selected: BTreeSet<OptionId>,
    policy: PlanOptions,
    inputs: InstallInputs,
    attempt: &Mutex<Attempt>,
    cancellation: &Cancellation,
) -> Completed {
    if cancellation.is_cancelled() {
        return Completed::Cancelled;
    }
    if context.minecraft.is_none()
        && let Err(error) = inputs
            .folder
            .check_available(context.data.path(DataPath::Profiles))
    {
        return Completed::Failed(error.to_string());
    }
    let resolving = context.task.stage(StageKind::ResolvePack);
    resolving.start();
    let plan = match plan_pack(&pack, &selected, policy, attempt, cancellation) {
        Ok(plan) => plan,
        Err(outcome) => return outcome,
    };
    resolving.done();
    let mut game = axlauncher_state::profile::Game::new(plan.game().minecraft());
    if let Some((kind, version)) = plan.game().loader() {
        game = game.with_loader(kind.as_str(), Some(version.to_owned()));
    }
    let minecraft = context.minecraft.as_ref().map(|(root, name)| {
        (
            root,
            name.as_str(),
            MinecraftPackSource {
                provider: pack.source().label().to_owned(),
                project_id: None,
                version_id: pack.version().to_owned(),
                file_name: pack.file_name().map(str::to_owned),
            },
        )
    });
    let staged = match StagedPack::new(
        plan,
        &context.data,
        &context.events,
        minecraft,
        context.task.clone(),
    ) {
        Ok(staged) => staged,
        Err(error) => return Completed::Failed(error),
    };
    install_pending(
        context,
        Box::new(PendingInstall {
            pack: staged,
            game,
            version: None,
            game_attempted: false,
        }),
        inputs,
        attempt,
        cancellation,
    )
}

fn plan_pack(
    pack: &Pack,
    selected: &BTreeSet<OptionId>,
    policy: PlanOptions,
    attempt: &Mutex<Attempt>,
    cancellation: &Cancellation,
) -> Result<axlauncher_modpack::InstallPlan, Completed> {
    lock(attempt).pack(ModpackPackState::Planning);
    let planning = crate::desktop::on_worker(async {
        tokio::select! {
            biased;
            () = cancellation.cancelled() => Err("Modpack installation cancelled.".to_owned()),
            result = pack.plan(selected, policy, &crate::desktop::curseforge::DesktopCurseForge) =>
                result.map_err(|error| error.to_string()),
        }
    });
    if cancellation.is_cancelled() {
        return Err(Completed::Cancelled);
    }
    planning
        .map_err(|error| Completed::Failed(error.to_string()))?
        .map_err(Completed::Failed)
}

pub(super) fn install_pending(
    context: &RunContext,
    mut pending: Box<PendingInstall>,
    inputs: InstallInputs,
    attempt: &Mutex<Attempt>,
    cancellation: &Cancellation,
) -> Completed {
    if cancellation.is_cancelled() {
        return Completed::Cancelled;
    }
    if context.minecraft.is_none()
        && let Err(error) = inputs
            .folder
            .check_available(context.data.path(DataPath::Profiles))
    {
        return pending_outcome(pending, Some(error.to_string()));
    }
    let InstallInputs {
        folder,
        local,
        options,
    } = inputs;
    let (pack_result, game_error) = prepare(
        context,
        &mut pending,
        &local,
        options,
        attempt,
        cancellation,
    );
    if cancellation.is_cancelled() {
        return Completed::Cancelled;
    }
    if pending.pack.is_ready()
        && let Some(version) = pending.version.take()
    {
        lock(attempt).pack(ModpackPackState::Publishing);
        if !context.task.begin_commit() {
            return Completed::Cancelled;
        }
        let publishing = context.task.stage(StageKind::Publish);
        publishing.start();
        if context.minecraft.is_some() {
            return publish_minecraft(context, *pending);
        }
        return match pending.pack.publish(&pending.game, &version, &folder) {
            Ok(_) => Completed::Installed {
                root_data_packs: pending.pack.has_root_data_packs(),
            },
            Err(error) => {
                context.task.abort_commit();
                context.task.reset_stage(StageKind::Publish);
                pending.version = Some(version);
                pending_outcome(pending, Some(error))
            }
        };
    }
    let error = match (pack_result.err(), game_error) {
        (Some(files), Some(game)) => Some(format!("{files}\n{game}")),
        (files, game) => files.or(game),
    };
    pending_outcome(pending, error)
}

fn publish_minecraft(context: &RunContext, pending: PendingInstall) -> Completed {
    let root_data_packs = pending.pack.has_root_data_packs();
    let published = InstallTarget::for_game(&pending.game)
        .ok_or("No supported installer for this game.".to_owned())
        .and_then(|target| {
            let stage = pending.pack.into_minecraft()?;
            stage.publish(&context.data, &context.events, &target)
        });
    match published {
        Ok(_) => Completed::Installed { root_data_packs },
        Err(error) => Completed::Failed(error),
    }
}

fn pending_outcome(pending: Box<PendingInstall>, error: Option<String>) -> Completed {
    let files = pending.pack.manual_files();
    Completed::NeedsFiles {
        pending,
        files,
        error,
    }
}

fn prepare(
    context: &RunContext,
    pending: &mut PendingInstall,
    local: &BTreeMap<String, PathBuf>,
    options: DownloadOptions,
    attempt: &Mutex<Attempt>,
    cancellation: &Cancellation,
) -> (Result<(), String>, Option<String>) {
    if pending.version.is_some() {
        lock(attempt).game(ModpackGameState::Ready);
        return (
            pending.pack.prepare(
                local,
                axlauncher_download_spi::DEFAULT_CONCURRENCY,
                cancellation,
                &|state| lock(attempt).pack(state),
            ),
            None,
        );
    }
    let (files, game) = prepare_together(context, pending, local, options, attempt, cancellation);
    match game {
        Ok(version) => {
            pending.version = Some(version);
            (files, None)
        }
        Err(error) => (files, Some(format!("Could not prepare Minecraft. {error}"))),
    }
}

fn prepare_together(
    context: &RunContext,
    pending: &mut PendingInstall,
    local: &BTreeMap<String, PathBuf>,
    options: DownloadOptions,
    attempt: &Mutex<Attempt>,
    cancellation: &Cancellation,
) -> (Result<(), String>, Result<String, String>) {
    let concurrency = axlauncher_download_spi::DEFAULT_CONCURRENCY;
    let retry = std::mem::replace(&mut pending.game_attempted, true);
    if retry {
        context.task.reset_install_stages();
    }
    let request = InstallTarget::for_game(&pending.game)
        .ok_or_else(|| "No supported installer for this game.".to_owned())
        .and_then(|target| {
            InstallRequest::new(&context.data, target, options, &context.events)
                .map(|request| request.with_retry(retry).with_task(context.task.clone()))
                .map_err(|error| error.to_string())
        });
    let minecraft = pending.pack.minecraft_stage();
    thread::scope(|scope| {
        // Java processors may block while running. The game worker stays
        // independent and is joined before the pack can publish.
        let worker = thread::Builder::new()
            .name("modpack-game".into())
            .spawn_scoped(scope, move || {
                prepare_game(request, minecraft.as_deref(), attempt, cancellation)
            });
        let files = pending
            .pack
            .prepare(local, concurrency, cancellation, &|state| {
                lock(attempt).pack(state)
            });
        let game = worker
            .map_err(|error| error.to_string())
            .and_then(|worker| {
                worker
                    .join()
                    .map_err(|_| "Minecraft preparation stopped unexpectedly.".to_owned())?
            });
        (files, game)
    })
}

fn prepare_game(
    request: Result<InstallRequest, String>,
    minecraft: Option<&StagedMinecraftPack>,
    attempt: &Mutex<Attempt>,
    cancellation: &Cancellation,
) -> Result<String, String> {
    let progress = |stage: axlauncher_install::prepare::Progress| {
        lock(attempt).game(ModpackGameState::Preparing(stage.into()));
    };
    let result = request.and_then(|request| match minecraft {
        Some(stage) => stage.prepare(request, progress),
        None => request.prepare(progress),
    });
    if !cancellation.is_cancelled() {
        let state = if result.is_ok() {
            ModpackGameState::Ready
        } else {
            ModpackGameState::Failed
        };
        lock(attempt).game(state);
    }
    result
}

fn lock(attempt: &Mutex<Attempt>) -> std::sync::MutexGuard<'_, Attempt> {
    attempt.lock().unwrap_or_else(PoisonError::into_inner)
}
