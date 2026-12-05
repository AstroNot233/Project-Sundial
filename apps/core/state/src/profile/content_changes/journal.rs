// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use axlauncher_domain::is_portable_directory_name;
use axlauncher_storage::{ManagedFile, move_file, remove_file_permanently, write_atomic};
use serde::{Deserialize, Serialize};

use super::{
    ContentDestination, ContentFileError, ContentFileStamp,
    resource_directory::{ResourceDirectory, require_directory, world_path},
};
use crate::profile::is_link;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum Location {
    Stage { job: String, name: String },
    Disabled(String),
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct Source(Location);

impl Source {
    pub(super) fn staged(root: &Path, path: &Path) -> io::Result<Self> {
        let relative = path
            .strip_prefix(root)
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        let (job, name) = relative
            .parent()
            .zip(relative.file_name())
            .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(Self(Location::Stage {
            job: portable(job.as_os_str())?,
            name: portable(name)?,
        }))
    }

    pub(super) fn disabled(name: &str) -> io::Result<Self> {
        Ok(Self(Location::Disabled(portable(name.as_ref())?)))
    }

    fn path(&self, folder: &ResourceDirectory, staging: &Path) -> io::Result<PathBuf> {
        match &self.0 {
            Location::Stage { job, name } => {
                validate_component(job)?;
                validate_component(name)?;
                let directory = staging.join(job);
                check_stage_directory(&directory)?;
                Ok(directory.join(name))
            }
            Location::Disabled(name) => {
                validate_component(name)?;
                Ok(folder.file_path(name))
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Change {
    source: Source,
    destination: String,
    stamp: ContentFileStamp,
}

impl Change {
    pub(super) fn new(source: Source, destination: String, stamp: ContentFileStamp) -> Self {
        Self {
            source,
            destination,
            stamp,
        }
    }

    pub(super) fn source(&self) -> &Source {
        &self.source
    }

    pub(super) fn destination(&self) -> &str {
        &self.destination
    }

    fn paths(&self, folder: &ResourceDirectory, staging: &Path) -> io::Result<(PathBuf, PathBuf)> {
        if !folder.is_enabled_filename(&self.destination) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok((
            self.source.path(folder, staging)?,
            folder.file_path(&self.destination),
        ))
    }

    fn apply(
        &self,
        folder: &ResourceDirectory,
        staging: &Path,
        move_one: impl Fn(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let (from, to) = self.paths(folder, staging)?;
        if file_stamp(&from)? != Some(self.stamp) {
            return Err(io::Error::other(
                "content source changed during publication",
            ));
        }
        move_one(&from, &to)
    }

    fn rollback(&self, folder: &ResourceDirectory, staging: &Path) -> io::Result<()> {
        let (from, to) = self.paths(folder, staging)?;
        if file_stamp(&from)? == Some(self.stamp) {
            return Ok(());
        }
        if file_stamp(&to)? != Some(self.stamp) {
            return match &self.source.0 {
                Location::Stage { .. } if !to.try_exists()? => Ok(()),
                _ => Err(io::Error::other(format!(
                    "content file changed during recovery: {}",
                    to.display()
                ))),
            };
        }
        move_file(&to, &from).or_else(|error| match &self.source.0 {
            Location::Stage { .. } if error.kind() == io::ErrorKind::NotFound => {
                remove_file_permanently(&to)
            }
            _ => Err(error),
        })
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Journal {
    destination: ContentDestination,
    world_stamp: Option<ContentFileStamp>,
    create_directory: bool,
    changes: Vec<Change>,
}

impl Journal {
    pub(super) fn new(
        destination: ContentDestination,
        world_stamp: Option<ContentFileStamp>,
        create_directory: bool,
        changes: Vec<Change>,
    ) -> Self {
        Self {
            destination,
            world_stamp,
            create_directory,
            changes,
        }
    }

    pub(super) fn read(path: &Path) -> io::Result<Option<Self>> {
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        match require_directory(parent) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
        if file_stamp(path)?.is_none() {
            return Ok(None);
        }
        serde_json::from_slice(&fs::read(path)?)
            .map(Some)
            .map_err(io::Error::from)
    }

    pub(super) fn write(&self, path: &Path) -> io::Result<()> {
        write_atomic(path, &serde_json::to_vec(self)?)
    }

    pub(super) fn apply(
        &self,
        folder: &ResourceDirectory,
        staging: &Path,
        journal: &Path,
        move_one: impl Fn(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.create_directory {
            fs::create_dir(folder.path())?;
        }
        for change in &self.changes {
            change.apply(folder, staging, &move_one)?;
        }
        fs::remove_file(journal)
    }

    pub(super) fn rollback(
        &self,
        folder: &ResourceDirectory,
        staging: &Path,
        journal: &Path,
    ) -> io::Result<()> {
        let exists = folder.exists().map_err(io::Error::other)?;
        if exists {
            self.restore_changes(folder, staging)?;
        }
        if self.create_directory {
            remove_empty_directory(folder.path())?;
        } else if !exists {
            return Err(io::ErrorKind::NotFound.into());
        }
        fs::remove_file(journal)
    }

    fn restore_changes(&self, folder: &ResourceDirectory, staging: &Path) -> io::Result<()> {
        let mut first = Ok(());
        for change in self.changes.iter().rev() {
            let restored = change.rollback(folder, staging);
            first = first.and(restored);
        }
        first
    }
}

pub(super) fn recover(directory: &Path, staging: &Path) -> io::Result<()> {
    let path = ManagedFile::ContentChangeJournal.path(staging);
    if let Some(journal) = Journal::read(&path)? {
        journal.recover(directory, staging, &path)?;
    }
    Ok(())
}

impl Journal {
    fn recover(&self, directory: &Path, staging: &Path, journal: &Path) -> io::Result<()> {
        let folder = match ResourceDirectory::new(directory, &self.destination) {
            Ok(folder) => folder,
            Err(ContentFileError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                return fs::remove_file(journal);
            }
            Err(error) => return Err(io::Error::other(error)),
        };
        if world_stamp(directory, &self.destination)? != self.world_stamp {
            return Err(io::Error::other("the content journal's world has changed"));
        }
        self.rollback(&folder, staging, journal)
    }
}

pub(super) fn world_stamp(
    directory: &Path,
    destination: &ContentDestination,
) -> io::Result<Option<ContentFileStamp>> {
    let ContentDestination::DataPacks(world) = destination else {
        return Ok(None);
    };
    let world = world_path(directory, world).map_err(io::Error::other)?;
    file_stamp(&ManagedFile::WorldMarker.path(&world))?
        .map(Some)
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

fn check_stage_directory(path: &Path) -> io::Result<()> {
    match require_directory(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn remove_empty_directory(path: &Path) -> io::Result<()> {
    match fs::remove_dir(path) {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Ok(())
        }
        result => result,
    }
}

pub(super) fn file_stamp(path: &Path) -> io::Result<Option<ContentFileStamp>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() || is_link(&metadata) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(Some(ContentFileStamp {
        size: metadata.len(),
        modified: metadata.modified()?,
    }))
}

fn portable(value: &std::ffi::OsStr) -> io::Result<String> {
    value
        .to_str()
        .filter(|name| is_portable_directory_name(name))
        .map(str::to_owned)
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

fn validate_component(name: &str) -> io::Result<()> {
    if !is_portable_directory_name(name) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}
