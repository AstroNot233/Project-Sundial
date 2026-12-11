// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! What one installation asks for, and the locks it holds while it runs.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_install::prepare::Progress;
use axlauncher_network::{DnsResolution, MirrorSettings};
use axlauncher_spi::LoaderKind;
use axlauncher_storage::{DataDir, DataPath, GameAccess, GameDir, GameLayout, RunMode};

/// The game version and optional loader build to install.
#[derive(Clone)]
pub struct Target {
    game_version: String,
    loader: Option<(LoaderKind, Option<String>)>,
}

impl Target {
    pub fn new(game_version: String, loader: Option<(LoaderKind, Option<String>)>) -> Self {
        Self {
            game_version,
            loader,
        }
    }

    pub fn game_version(&self) -> &str {
        &self.game_version
    }

    pub fn loader(&self) -> Option<(LoaderKind, Option<&str>)> {
        self.loader
            .as_ref()
            .map(|(kind, build)| (*kind, build.as_deref()))
    }
}

/// The registered Java executables and the preferred one for each major version.
pub struct JavaPaths {
    registered: Vec<PathBuf>,
    preferred: Vec<(u32, PathBuf)>,
}

impl JavaPaths {
    pub fn new(registered: Vec<PathBuf>, preferred: Vec<(u32, PathBuf)>) -> Self {
        Self {
            registered,
            preferred,
        }
    }

    pub fn into_paths(self) -> (Vec<PathBuf>, Vec<(u32, PathBuf)>) {
        (self.registered, self.preferred)
    }
}

/// The version folder and same-filesystem staging chosen for a Minecraft root.
pub struct MinecraftInstall {
    root: PathBuf,
    work: MinecraftWork,
    name: String,
}

enum MinecraftWork {
    Stage(PathBuf),
    Repair(PathBuf),
}

impl MinecraftInstall {
    pub fn staged(game: &GameDir, name: String, staging: PathBuf) -> Self {
        Self {
            root: game.root().to_path_buf(),
            work: MinecraftWork::Stage(staging),
            name,
        }
    }

    pub fn repair(game: &GameDir, name: String, directory: PathBuf) -> Self {
        Self {
            root: game.root().to_path_buf(),
            work: MinecraftWork::Repair(directory),
            name,
        }
    }

    pub fn tree(&self, data: &DataDir) -> GameDir {
        GameDir::new(
            &self.root,
            GameLayout::Minecraft {
                launcher_cache: data.path(DataPath::Cache).to_path_buf(),
            },
        )
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn staging(&self) -> Option<&Path> {
        match &self.work {
            MinecraftWork::Stage(path) => Some(path),
            MinecraftWork::Repair(_) => None,
        }
    }

    pub fn repair_directory(&self) -> Option<&Path> {
        match &self.work {
            MinecraftWork::Repair(path) => Some(path),
            MinecraftWork::Stage(_) => None,
        }
    }
}

/// One installation request and the locks its caller already holds.
pub struct Command {
    pub(super) target: Target,
    pub(super) mirrors: MirrorSettings,
    pub(super) dns: DnsResolution,
    pub(super) concurrency: usize,
    pub(super) java: JavaPaths,
    pub(super) minecraft: Option<MinecraftInstall>,
    pub(super) required_java: Option<u32>,
    host_lock: Option<Arc<[fs::File]>>,
    workspace_lock: Option<fs::File>,
}

impl Command {
    pub fn new(
        target: Target,
        mirrors: MirrorSettings,
        dns: DnsResolution,
        concurrency: usize,
        java: JavaPaths,
    ) -> Self {
        Self {
            target,
            mirrors,
            dns,
            concurrency,
            java,
            minecraft: None,
            required_java: None,
            host_lock: None,
            workspace_lock: None,
        }
    }

    pub fn with_minecraft(mut self, install: MinecraftInstall, lock: Arc<[fs::File]>) -> Self {
        self.minecraft = Some(install);
        self.host_lock = Some(lock);
        self
    }

    pub fn with_required_java(mut self, major: u32) -> Self {
        self.required_java = Some(major);
        self
    }

    /// Keeps the workspace lock for the whole installation.
    pub fn with_workspace_lock(mut self, lock: Option<&fs::File>) -> Result<Self, String> {
        self.workspace_lock = lock
            .map(fs::File::try_clone)
            .transpose()
            .map_err(|error| error.to_string())?;
        Ok(self)
    }

    /// The game and workspace locks every write of this installation runs under.
    pub(super) fn lock(&mut self, data: &DataDir) -> Result<Vec<fs::File>, String> {
        let workspace = self.workspace_lock.take();
        if workspace.is_none() && data.mode() == RunMode::Installed {
            return Err("The caller did not lock the current workspace.".into());
        }
        let mut locks = self
            .lock_game(data)?
            .iter()
            .map(fs::File::try_clone)
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|error| error.to_string())?;
        locks.extend(workspace);
        Ok(locks)
    }

    fn lock_game(&self, data: &DataDir) -> Result<Arc<[fs::File]>, String> {
        if self.required_java.is_some() {
            return Ok(Arc::from([]));
        }
        if let Some(lock) = &self.host_lock {
            return Ok(Arc::clone(lock));
        }
        if self.minecraft.is_some() {
            return Err("The caller did not lock the Minecraft tree.".into());
        }
        data.game()
            .lock(GameAccess::Install)
            .map(|lock| Arc::from([lock]))
            .map_err(|error| format!("Cannot lock shared game files: {error}"))
    }
}

/// Safe installation observations for the caller's progress view.
#[derive(Clone, Copy)]
pub enum Update {
    Progress(Progress),
    RetryingAfterJava,
    Cancelled,
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/owners/installation/install_runtime/src/session/request.rs"]
mod tests;
