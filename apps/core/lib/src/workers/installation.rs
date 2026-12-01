//! The installation worker receives only the paths and public preferences it
//! needs, and answers through correlated host callbacks.

use std::path::PathBuf;

use axlauncher_install::prepare::Progress;
use axlauncher_network::MirrorSettings;
use axlauncher_spi::LoaderKind;
use axlauncher_storage::DataDir;
use serde::{Deserialize, Serialize};

use crate::downloads::File;
use crate::path::DataRoots;

#[derive(Deserialize, Serialize)]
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
    concurrency: usize,
    java: JavaPaths,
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
            concurrency,
            java,
        }
    }

    pub fn into_install(
        self,
    ) -> std::io::Result<(DataDir, Target, MirrorSettings, usize, JavaPaths)> {
        let data = self.roots.rebuild()?;
        Ok((data, self.target, self.mirrors, self.concurrency, self.java))
    }

    pub(crate) fn uses_data(&self, data: &DataDir) -> bool {
        self.roots.matches(data)
    }

    pub(crate) fn accepts(&self, version: &str) -> bool {
        self.target.accepts(version)
    }
}

pub use crate::installer_client::{install, install_traced};

#[derive(Deserialize, Serialize)]
pub enum Reply {
    Progress(Progress),
    RetryingAfterJava,
    Cancelled,
    Download {
        callback: u64,
        file: File,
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
