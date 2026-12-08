// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;
use std::{fs, io, path::PathBuf};

use axlauncher_launch::version;
use axlauncher_storage::{
    ContentWriterLock, FolderRemoval, GameAccess, GameDir, is_real_directory, remove_folder,
};
use same_file::is_same_file;
use serde::Deserialize;

use crate::{SettingChange, SidecarError, check_writable_tree, sidecar};

pub(super) mod rename;

/// A registered version reserved against installation, launch and conflicting writes.
pub struct FolderEdits<'a> {
    game: &'a GameDir,
    folder: &'a str,
    directory: PathBuf,
    _content: ContentWriterLock,
    _shared_content: Option<ContentWriterLock>,
    _install: fs::File,
    _version: fs::File,
}

impl<'a> FolderEdits<'a> {
    pub fn new(game: &'a GameDir, folder: &'a str) -> io::Result<Self> {
        check_writable_tree(game)?;
        let install = game.lock(GameAccess::Install).map_err(io::Error::other)?;
        let directory = version_directory(game, folder)?;
        let version = game
            .lock(GameAccess::EditVersion(folder))
            .map_err(io::Error::other)?;
        let content =
            ContentWriterLock::for_minecraft(game.root(), &directory).map_err(io::Error::other)?;
        let shared_content = if sidecar::read(&directory).is_ok_and(|settings| !settings.isolated())
        {
            Some(
                ContentWriterLock::for_minecraft(game.root(), game.root())
                    .map_err(io::Error::other)?,
            )
        } else {
            None
        };
        Ok(Self {
            game,
            folder,
            directory,
            _content: content,
            _shared_content: shared_content,
            _install: install,
            _version: version,
        })
    }

    pub fn rename(&self, name: &str) -> io::Result<PathBuf> {
        check_folder(name)?;
        if self.folder == name {
            return Ok(self.directory.clone());
        }
        reject_dependents(self.game, self.folder)?;
        rename::rename(self.game, self.folder, &self.directory, name)
    }

    pub fn remove(&self) -> io::Result<FolderRemoval> {
        reject_dependents(self.game, self.folder)?;
        remove_folder(&self.directory)
    }

    pub fn configure(&self, change: SettingChange) -> Result<(), SidecarError> {
        sidecar::change(self.game, &self.directory, change)
    }

    pub fn unlink_pack(&self) -> Result<bool, SidecarError> {
        sidecar::unlink_pack(self.game, &self.directory)
    }
}

/// The session total is updated without holding the whole tree's install lock.
pub fn record_playtime(game: &GameDir, folder: &str, duration: Duration) -> io::Result<()> {
    check_writable_tree(game)?;
    let directory = version_directory(game, folder)?;
    let _writer =
        ContentWriterLock::for_minecraft(game.root(), &directory).map_err(io::Error::other)?;
    sidecar::record_playtime(game, &directory, duration).map_err(io::Error::from)
}

pub(super) fn version_directory(game: &GameDir, folder: &str) -> io::Result<PathBuf> {
    check_folder(folder)?;
    let directory = game.versions().join(folder);
    if !is_real_directory(&directory.symlink_metadata()?) {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    Ok(directory)
}

fn check_folder(folder: &str) -> io::Result<()> {
    if !axlauncher_domain::is_version_id(folder) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Enter a valid Minecraft version folder name.",
        ));
    }
    Ok(())
}

pub(super) fn reject_dependents(game: &GameDir, folder: &str) -> io::Result<()> {
    for entry in fs::read_dir(game.versions())? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name == folder || !is_real_directory(&entry.path().symlink_metadata()?) {
            continue;
        }
        if let Ok(reference) = version::read_document::<References>(game, name)
            && reference.points_to(game, folder)?
            && !same_folder(game, name, folder)?
        {
            return Err(io::Error::other(format!(
                "Minecraft version {name} references {folder}."
            )));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct References {
    #[serde(rename = "inheritsFrom")]
    inherits: Option<String>,
    jar: Option<String>,
}

impl References {
    fn points_to(&self, game: &GameDir, folder: &str) -> io::Result<bool> {
        [self.inherits.as_deref(), self.jar.as_deref()]
            .into_iter()
            .flatten()
            .try_fold(false, |found, reference| {
                Ok(found || same_folder(game, reference, folder)?)
            })
    }
}

fn same_folder(game: &GameDir, candidate: &str, folder: &str) -> io::Result<bool> {
    if candidate == folder {
        return Ok(true);
    }
    if !axlauncher_domain::is_version_id(candidate) {
        return Ok(false);
    }
    let candidate = game.versions().join(candidate);
    match candidate.symlink_metadata() {
        Ok(metadata) if is_real_directory(&metadata) => {
            is_same_file(candidate, game.versions().join(folder))
        }
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/minecraft_instances/src/mutations.rs"]
mod tests;
