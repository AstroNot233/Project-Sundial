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

pub(super) struct ResourceDirectory {
    path: PathBuf,
    kind: ResourceKind,
    name: &'static str,
}

impl ResourceDirectory {
    pub(super) fn new(directory: &Path, kind: ResourceKind) -> Result<Self, ContentFileError> {
        let ResourceKind::Mod = kind else {
            return Err(ContentFileError::InvalidPath);
        };
        let location = ManagedFile::InstanceMods;
        Ok(Self {
            path: location.path(directory),
            kind,
            name: super::resources::MODS_FOLDER,
        })
    }

    pub(super) fn existing(directory: &Path, kind: ResourceKind) -> Result<Self, ContentFileError> {
        let folder = Self::new(directory, kind)?;
        if !folder.exists()? {
            return Err(ContentFileError::Changed);
        }
        Ok(folder)
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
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
        let (folder, leaf) = path.split_once('/').ok_or(ContentFileError::InvalidPath)?;
        if folder != self.name || leaf.contains('/') || !relative_path(path) {
            return Err(ContentFileError::InvalidPath);
        }
        let state = toggle_state(self.kind, path).ok_or(ContentFileError::InvalidPath)?;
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
        let path = format!("{}/{name}", self.name);
        let (_, state) = self.content_file(&path)?;
        Ok(if enabled { path } else { state.counterpart })
    }

    pub(super) fn is_enabled_filename(&self, name: &str) -> bool {
        is_enabled_filename(self.kind, name)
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

/// A replacement must be a portable filename for an enabled mod archive.
pub fn is_enabled_mod_filename(name: &str) -> bool {
    is_enabled_filename(ResourceKind::Mod, name)
}

fn is_enabled_filename(kind: ResourceKind, name: &str) -> bool {
    is_portable_directory_name(name) && toggle_state(kind, name).is_some_and(|state| state.enabled)
}
