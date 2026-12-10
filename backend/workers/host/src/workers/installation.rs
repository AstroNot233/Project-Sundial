//! The installation worker receives only the paths and public preferences it
//! needs, and answers through correlated host callbacks.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use axlauncher_install::prepare::Progress;
use axlauncher_network::{DnsResolution, MirrorSettings};
use axlauncher_spi::LoaderKind;
use axlauncher_storage::{DataDir, DataPath, GameAccess, GameDir, GameLayout, RunMode};
use serde::{Deserialize, Serialize};

use crate::downloads::File;
use crate::path::DataRoots;

#[derive(Clone, Deserialize, Serialize)]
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

    fn accepts(&self, version: &str) -> bool {
        axlauncher_domain::is_version_id(version)
            && (self.loader.is_some() || version == self.game_version)
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct NativePath(#[serde(with = "crate::path")] PathBuf);

impl From<PathBuf> for NativePath {
    fn from(path: PathBuf) -> Self {
        Self(path)
    }
}

impl From<NativePath> for PathBuf {
    fn from(path: NativePath) -> Self {
        path.0
    }
}

#[derive(Deserialize, Serialize)]
pub struct JavaPaths {
    registered: Vec<NativePath>,
    preferred: Vec<(u32, NativePath)>,
}

impl JavaPaths {
    pub fn new(registered: Vec<PathBuf>, preferred: Vec<(u32, PathBuf)>) -> Self {
        Self {
            registered: registered.into_iter().map(Into::into).collect(),
            preferred: preferred
                .into_iter()
                .map(|(major, path)| (major, path.into()))
                .collect(),
        }
    }

    pub fn into_paths(self) -> (Vec<PathBuf>, Vec<(u32, PathBuf)>) {
        (
            self.registered.into_iter().map(Into::into).collect(),
            self.preferred
                .into_iter()
                .map(|(major, path)| (major, path.into()))
                .collect(),
        )
    }
}

#[derive(Deserialize, Serialize)]
pub struct Command {
    roots: DataRoots,
    target: Target,
    mirrors: MirrorSettings,
    dns: DnsResolution,
    concurrency: usize,
    java: JavaPaths,
    minecraft: Option<MinecraftInstall>,
    required_java: Option<u32>,
    #[serde(skip)]
    host_lock: Option<Arc<[fs::File]>>,
    #[serde(skip)]
    workspace_lock: Option<fs::File>,
}

/// The version folder and same-filesystem staging chosen by the host.
#[derive(Deserialize, Serialize)]
pub struct MinecraftInstall {
    root: NativePath,
    work: MinecraftWork,
    name: String,
}

#[derive(Deserialize, Serialize)]
enum MinecraftWork {
    Stage(NativePath),
    Repair(NativePath),
}

impl MinecraftInstall {
    pub fn staged(game: &GameDir, name: String, staging: PathBuf) -> Self {
        Self {
            root: game.root().to_path_buf().into(),
            work: MinecraftWork::Stage(staging.into()),
            name,
        }
    }

    pub fn repair(game: &GameDir, name: String, directory: PathBuf) -> Self {
        Self {
            root: game.root().to_path_buf().into(),
            work: MinecraftWork::Repair(directory.into()),
            name,
        }
    }

    pub fn tree(&self, data: &DataDir) -> GameDir {
        GameDir::new(
            &self.root.0,
            GameLayout::Minecraft {
                launcher_cache: data.path(DataPath::Cache).to_path_buf(),
            },
        )
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn staging(&self) -> Option<&std::path::Path> {
        match &self.work {
            MinecraftWork::Stage(path) => Some(&path.0),
            MinecraftWork::Repair(_) => None,
        }
    }

    pub fn repair_directory(&self) -> Option<&std::path::Path> {
        match &self.work {
            MinecraftWork::Repair(path) => Some(&path.0),
            MinecraftWork::Stage(_) => None,
        }
    }
}

impl Command {
    pub fn new(
        data: &DataDir,
        target: Target,
        mirrors: MirrorSettings,
        concurrency: usize,
        java: JavaPaths,
    ) -> Self {
        Self {
            roots: DataRoots::capture(data),
            target,
            mirrors,
            dns: crate::dns_resolution(),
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

    pub fn required_java(&self) -> Option<u32> {
        self.required_java
    }

    /// Shares the workspace lock with the worker reaper and relayed writers.
    pub fn with_workspace_lock(mut self, lock: Option<&fs::File>) -> Result<Self, String> {
        self.workspace_lock = lock
            .map(fs::File::try_clone)
            .transpose()
            .map_err(|error| error.to_string())?;
        Ok(self)
    }

    pub fn into_install(
        self,
    ) -> std::io::Result<(
        DataDir,
        Target,
        (MirrorSettings, DnsResolution),
        usize,
        JavaPaths,
        Option<MinecraftInstall>,
    )> {
        let data = self.roots.rebuild()?;
        Ok((
            data,
            self.target,
            (self.mirrors, self.dns),
            self.concurrency,
            self.java,
            self.minecraft,
        ))
    }

    pub(crate) fn lock(&mut self, data: &DataDir) -> Result<Arc<[fs::File]>, String> {
        let workspace = self.workspace_lock.take();
        if workspace.is_none() && data.mode() == RunMode::Installed {
            return Err("The host did not lock the current workspace.".into());
        }
        let game = self.lock_game(data)?;
        let Some(workspace) = workspace else {
            return Ok(game);
        };
        let mut locks = game
            .iter()
            .map(fs::File::try_clone)
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|error| error.to_string())?;
        locks.push(workspace);
        Ok(locks.into())
    }

    fn lock_game(&self, data: &DataDir) -> Result<Arc<[fs::File]>, String> {
        if self.required_java.is_some() {
            return Ok(Arc::from([]));
        }
        if let Some(lock) = &self.host_lock {
            return Ok(Arc::clone(lock));
        }
        if self.minecraft.is_some() {
            return Err("The host did not lock the Minecraft tree.".into());
        }
        data.game()
            .lock(GameAccess::Install)
            .map(|lock| Arc::from([lock]))
            .map_err(|error| format!("Cannot lock shared game files: {error}"))
    }

    pub(crate) fn uses_data(&self, data: &DataDir) -> bool {
        self.roots.matches(data)
    }

    pub(crate) fn accepts(&self, version: &str) -> bool {
        self.minecraft.as_ref().map_or_else(
            || self.target.accepts(version),
            |staged| staged.name == version,
        )
    }
}

pub use crate::installer_client::{install, install_traced, lock_runtime};

#[derive(Deserialize, Serialize)]
pub enum Reply {
    Progress(Progress),
    RetryingAfterJava,
    Cancelled,
    Download {
        callback: u64,
        file: File,
    },
    HoldRuntime {
        callback: u64,
        directory: NativePath,
    },
    ReleaseRuntime {
        directory: NativePath,
    },
    RegisterJava {
        callback: u64,
        major: u32,
        executable: NativePath,
    },
    Resolved(String),
}

/// Reports safe installation observations from the worker and host.
#[derive(Clone, Copy)]
pub enum Update {
    Progress(Progress),
    RetryingAfterJava,
    Cancelled,
}
