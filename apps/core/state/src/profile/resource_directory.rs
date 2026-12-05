// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use axlauncher_domain::is_portable_directory_name;
use axlauncher_storage::{ManagedFile, move_file};

use serde::{Deserialize, Serialize};
use std::time::SystemTime;

use super::{ResourceKind, ToggleState, is_link, relative_path, toggle_state};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct ContentFileStamp {
    pub size: u64,
    pub modified: SystemTime,
}

#[derive(Debug, thiserror::Error)]
pub enum ContentFileError {
    #[error("the selected instance has changed")]
    InstanceChanged,
    #[error("invalid instance content path")]
    InvalidPath,
    #[error("the selected file has changed")]
    Changed,
    #[error("the file is in use")]
    InUse,
    #[error("the destination already exists")]
    TargetExists,
    #[error("the recycle bin is unavailable")]
    RecycleUnsupported,
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub(super) fn require_directory(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

pub(super) fn staging_error(error: io::Error) -> ContentFileError {
    if error.kind() == io::ErrorKind::InvalidInput {
        return ContentFileError::InvalidPath;
    }
    file_error(error)
}

pub(super) fn file_error(error: io::Error) -> ContentFileError {
    match error.kind() {
        io::ErrorKind::ResourceBusy => ContentFileError::InUse,
        io::ErrorKind::AlreadyExists => ContentFileError::TargetExists,
        _ => error.into(),
    }
}

/// The instance directory where a content transaction publishes its archives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentDestination {
    Mods,
    ResourcePacks,
    ShaderPacks,
    DataPacks(String),
}

impl ContentDestination {
    pub fn kind(&self) -> ResourceKind {
        match self {
            Self::Mods => ResourceKind::Mod,
            Self::ResourcePacks => ResourceKind::ResourcePack,
            Self::ShaderPacks => ResourceKind::ShaderPack,
            Self::DataPacks(_) => ResourceKind::DataPack,
        }
    }

    fn path(&self, root: &Path) -> Result<PathBuf, ContentFileError> {
        let folder = match self {
            Self::Mods => ManagedFile::InstanceMods.path(root),
            Self::ResourcePacks => ManagedFile::InstanceResourcePacks.path(root),
            Self::ShaderPacks => ManagedFile::InstanceShaderPacks.path(root),
            Self::DataPacks(world) => ManagedFile::WorldDataPacks.path(&world_path(root, world)?),
        };
        Ok(folder)
    }

    pub(super) fn relative_directory(&self) -> std::borrow::Cow<'_, str> {
        match self {
            Self::Mods => super::resources::MODS_FOLDER.into(),
            Self::ResourcePacks => super::resources::RESOURCE_PACKS_FOLDER.into(),
            Self::ShaderPacks => super::resources::SHADER_PACKS_FOLDER.into(),
            Self::DataPacks(world) => format!("saves/{world}/datapacks").into(),
        }
    }

    /// A portable archive name with the enabled extension for this destination.
    pub fn accepts(&self, name: &str) -> bool {
        is_portable_directory_name(name)
            && toggle_state(self.kind(), name).is_some_and(|state| state.enabled)
    }
}

pub(super) fn world_path(root: &Path, world: &str) -> Result<PathBuf, ContentFileError> {
    if !is_portable_directory_name(world) {
        return Err(ContentFileError::InvalidPath);
    }
    let saves = ManagedFile::InstanceSaves.path(root);
    require_directory(&saves)?;
    let path = saves.join(world);
    require_directory(&path)?;
    Ok(path)
}

pub(super) struct ResourceDirectory {
    path: PathBuf,
    destination: ContentDestination,
}

impl ResourceDirectory {
    pub(super) fn new(
        directory: &Path,
        destination: &ContentDestination,
    ) -> Result<Self, ContentFileError> {
        Ok(Self {
            path: destination.path(directory)?,
            destination: destination.clone(),
        })
    }

    pub(super) fn existing(
        directory: &Path,
        destination: ContentDestination,
    ) -> Result<Self, ContentFileError> {
        let folder = Self::new(directory, &destination)?;
        if !folder.exists()? {
            return Err(ContentFileError::Changed);
        }
        Ok(folder)
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn destination(&self) -> &ContentDestination {
        &self.destination
    }

    pub(super) fn exists(&self) -> Result<bool, ContentFileError> {
        match require_directory(&self.path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(staging_error(error)),
        }
    }

    pub(super) fn file_path(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    pub(super) fn content_file<'a>(
        &self,
        path: &'a str,
    ) -> Result<(&'a str, ToggleState), ContentFileError> {
        let (folder, leaf) = path.rsplit_once('/').ok_or(ContentFileError::InvalidPath)?;
        if folder != self.destination.relative_directory() || !relative_path(path) {
            return Err(ContentFileError::InvalidPath);
        }
        let state =
            toggle_state(self.destination.kind(), path).ok_or(ContentFileError::InvalidPath)?;
        Ok((leaf, state))
    }

    pub(super) fn replacement_path(
        &self,
        name: &str,
        enabled: bool,
    ) -> Result<String, ContentFileError> {
        if !self.is_enabled_filename(name) {
            return Err(ContentFileError::InvalidPath);
        }
        let path = format!("{}/{name}", self.destination.relative_directory());
        let (_, state) = self.content_file(&path)?;
        Ok(if enabled { path } else { state.counterpart })
    }

    pub(super) fn is_enabled_filename(&self, name: &str) -> bool {
        self.destination.accepts(name)
    }

    pub(super) fn check_collision(&self, old: &str, target: &str) -> Result<(), ContentFileError> {
        let collision = fs::read_dir(&self.path)?.try_fold(false, |found, entry| {
            let name = entry?.file_name();
            Ok::<_, io::Error>(found || (name != old && name.eq_ignore_ascii_case(target)))
        })?;
        if collision {
            return Err(ContentFileError::TargetExists);
        }
        Ok(())
    }

    pub(super) fn toggle(&self, name: &str, state: ToggleState) -> Result<(), ContentFileError> {
        let (target, _) = self.content_file(&state.counterpart)?;
        self.check_collision(name, target)?;
        move_file(&self.file_path(name), &self.file_path(target)).map_err(file_error)
    }
}
