// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Prepares and publishes an instance from a validated modpack plan.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::thread;

use axlauncher_core::install::prepare::Progress as GameProgress;
use axlauncher_core::state::{
    MinecraftRoot,
    profile::{Game, ProfileFolderName},
};
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_modpack::{ModpackPlugin, OptionId, Pack, PlanOptions};

use axlauncher_core::desktop::{
    curseforge::DesktopCurseForge,
    events::DesktopEvents,
    installation::{InstallRequest, InstallTarget, MinecraftPackSource},
    sources::DownloadOptions,
};

mod acquisition;
pub(super) use acquisition::ManualFile;
use acquisition::StagedPack;

pub(super) enum Outcome {
    Failed(String),
    Installed {
        root_data_packs: bool,
    },
    Pending {
        install: Box<PendingInstall>,
        files: Vec<ManualFile>,
        error: Option<String>,
    },
}

pub(super) struct PendingInstall {
    data: DataDir,
    events: DesktopEvents,
    pack: StagedPack,
    game: Game,
    version: Option<String>,
    game_attempted: bool,
}

#[derive(Clone, Copy)]
pub(super) enum ProgressUpdate {
    Pack(PackState),
    Game(GameState),
}

#[derive(Clone, Copy, Default)]
pub(super) enum PackState {
    #[default]
    Planning,
    Downloading {
        processed: usize,
        total: usize,
        done_bytes: u64,
        total_bytes: u64,
    },
    Supplying,
    ManualFiles,
    Copying,
    Ready,
    Failed,
    Publishing,
}

#[derive(Clone, Copy, Default)]
pub(super) enum GameState {
    #[default]
    Pending,
    Preparing(GameProgress),
    Ready,
    Failed,
}

pub(super) fn inspect(path: &Path) -> Result<Pack, String> {
    ModpackPlugin::builtin()
        .inspect(path)
        .map_err(|error| error.to_string())
}

pub(super) fn install(
    data: DataDir,
    pack: &Pack,
    (folder, minecraft): (&ProfileFolderName, Option<(&MinecraftRoot, &str)>),
    (selected, policy): (&BTreeSet<OptionId>, PlanOptions),
    options: DownloadOptions,
    events: DesktopEvents,
    report: impl Fn(ProgressUpdate) + Sync,
) -> Result<Outcome, String> {
    if minecraft.is_none() {
        folder
            .check_available(data.path(DataPath::Profiles))
            .map_err(|error| error.to_string())?;
    }
    report(ProgressUpdate::Pack(PackState::Planning));
    let plan = install_runtime()?
        .block_on(pack.plan(selected, policy, &DesktopCurseForge))
        .map_err(|error| error.to_string())?;
    let mut game = Game::new(plan.game().minecraft());
    if let Some((kind, version)) = plan.game().loader() {
        game = game.with_loader(kind.as_str(), Some(version.to_owned()));
    }
    let minecraft = minecraft.map(|(root, name)| {
        (
            root,
            name,
            MinecraftPackSource {
                provider: pack.source().label().to_owned(),
                project_id: None,
                version_id: pack.version().to_owned(),
                file_name: pack.file_name().map(str::to_owned),
            },
        )
    });
    let staged = StagedPack::new(plan, &data, &events, minecraft)?;
    Ok(Box::new(PendingInstall {
        data,
        events,
        pack: staged,
        game,
        version: None,
        game_attempted: false,
    })
    .resume(folder, &BTreeMap::new(), options, report))
}

impl PendingInstall {
    pub(in crate::modpacks) fn minecraft_destination(&self) -> bool {
        self.pack.is_minecraft()
    }

    pub(in crate::modpacks) fn resume(
        mut self: Box<Self>,
        folder: &ProfileFolderName,
        local: &BTreeMap<String, PathBuf>,
        options: DownloadOptions,
        report: impl Fn(ProgressUpdate) + Sync,
    ) -> Outcome {
        if self.pack.is_minecraft() {
            return self.resume_minecraft(local, options, report);
        }
        if let Err(error) = folder.check_available(self.data.path(DataPath::Profiles)) {
            return self.pending(Some(error.to_string()));
        }
        let (pack_result, game_error) = self.prepare(local, options, &report);
        if self.pack.is_ready()
            && let Some(version) = self.version.take()
        {
            report(ProgressUpdate::Pack(PackState::Publishing));
            return self.publish(folder, version);
        }
        let error = match (pack_result.err(), game_error) {
            (Some(files), Some(game)) => Some(format!("{files}\n{game}")),
            (files, game) => files.or(game),
        };
        self.pending(error)
    }

    fn resume_minecraft(
        mut self: Box<Self>,
        local: &BTreeMap<String, PathBuf>,
        options: DownloadOptions,
        report: impl Fn(ProgressUpdate),
    ) -> Outcome {
        let prepared = self.pack.prepare(local, options.concurrency(), &|state| {
            report(ProgressUpdate::Pack(state))
        });
        if let Err(error) = prepared {
            return Outcome::Failed(error);
        }
        if !self.pack.is_ready() {
            return self.pending(None);
        }
        let root_data_packs = self.pack.has_root_data_packs();
        let installed = self.install_minecraft(options, &report);
        match installed {
            Ok(_) => {
                report(ProgressUpdate::Game(GameState::Ready));
                Outcome::Installed { root_data_packs }
            }
            Err(error) => {
                report(ProgressUpdate::Game(GameState::Failed));
                Outcome::Failed(error)
            }
        }
    }

    fn install_minecraft(
        self,
        options: DownloadOptions,
        report: &impl Fn(ProgressUpdate),
    ) -> Result<PathBuf, String> {
        let target =
            InstallTarget::for_game(&self.game).ok_or("No supported installer for this game.")?;
        let request = InstallRequest::new(&self.data, target, options, &self.events)
            .map_err(|error| error.to_string())?;
        let stage = self
            .pack
            .into_minecraft()
            .ok_or("Expected a Minecraft pack stage.")?;
        stage.install(request, |progress| {
            report(ProgressUpdate::Game(GameState::Preparing(progress)))
        })
    }

    fn publish(mut self: Box<Self>, folder: &ProfileFolderName, version: String) -> Outcome {
        match self.pack.publish(&self.game, &version, folder) {
            Ok(_) => Outcome::Installed {
                root_data_packs: self.pack.has_root_data_packs(),
            },
            Err(error) => {
                self.version = Some(version);
                self.pending(Some(error))
            }
        }
    }

    fn pending(self: Box<Self>, error: Option<String>) -> Outcome {
        Outcome::Pending {
            files: self.pack.manual_files(),
            install: self,
            error,
        }
    }

    fn prepare(
        &mut self,
        local: &BTreeMap<String, PathBuf>,
        options: DownloadOptions,
        report: &(impl Fn(ProgressUpdate) + Sync),
    ) -> (Result<(), String>, Option<String>) {
        let report_pack = |state| report(ProgressUpdate::Pack(state));
        if self.version.is_some() {
            report(ProgressUpdate::Game(GameState::Ready));
            return (
                self.pack
                    .prepare(local, options.concurrency(), &report_pack),
                None,
            );
        }
        let (files, game) = prepare_together(self, local, options, report);
        match game {
            Ok(version) => {
                self.version = Some(version);
                (files, None)
            }
            Err(error) => (files, Some(format!("Could not prepare Minecraft. {error}"))),
        }
    }
}

fn prepare_together(
    install: &mut PendingInstall,
    local: &BTreeMap<String, PathBuf>,
    options: DownloadOptions,
    report: &(impl Fn(ProgressUpdate) + Sync),
) -> (Result<(), String>, Result<String, String>) {
    let concurrency = options.concurrency();
    let retry = std::mem::replace(&mut install.game_attempted, true);
    let request = InstallTarget::for_game(&install.game)
        .ok_or_else(|| "No supported installer for this game.".to_owned())
        .and_then(|target| {
            InstallRequest::new(&install.data, target, options, &install.events)
                .map(|request| request.with_retry(retry))
                .map_err(|error| error.to_string())
        });
    thread::scope(|scope| {
        // Java processors may block while running. The game worker stays
        // independent and is joined before the install can publish or pause.
        let worker = thread::Builder::new()
            .name("modpack-game".into())
            .spawn_scoped(scope, move || prepare_game(request, report));
        let files = install.pack.prepare(local, concurrency, &|state| {
            report(ProgressUpdate::Pack(state))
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

fn install_runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())
}

fn prepare_game(
    request: Result<InstallRequest, String>,
    report: &impl Fn(ProgressUpdate),
) -> Result<String, String> {
    let result = request.and_then(|request| {
        request.prepare(|stage| report(ProgressUpdate::Game(GameState::Preparing(stage))))
    });
    let state = if result.is_ok() {
        GameState::Ready
    } else {
        GameState::Failed
    };
    report(ProgressUpdate::Game(state));
    result
}

#[cfg(test)]
#[path = "../../../../tests/apps/frontend/src/modpacks/service.rs"]
mod tests;
