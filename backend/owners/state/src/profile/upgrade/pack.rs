// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use axlauncher_domain::pack::{PackLock, PackPath};
use axlauncher_storage::{AtomicFile, ManagedFile, move_file};

use super::super::{Profile, StagedProfile, is_link, pack::write_staged_lock};

/// Reads a pack path without traversing links in the instance.
pub fn upgrade_pack_file(directory: &Path, path: &PackPath) -> io::Result<Option<PathBuf>> {
    let file = pack_file(directory, path, false)?;
    Ok(optional_file(&file)?.then_some(file))
}

impl StagedProfile {
    /// Reads an upgrade input from the private copy without following links.
    pub fn upgrade_pack_file(&self, path: &PackPath) -> io::Result<Option<PathBuf>> {
        upgrade_pack_file(self.directory(), path)
    }

    /// Installs a verified file at a vacant path in the private copy.
    pub fn write_upgrade_file(&self, path: &PackPath, verified: &Path) -> io::Result<()> {
        require_file(verified)?;
        let target = pack_file(self.directory(), path, true)?;
        move_file(verified, &target)
    }

    /// Replaces a pack file within staging, allowing its name to change.
    pub fn replace_upgrade_file(
        &self,
        previous: &PackPath,
        next: &PackPath,
        verified: &Path,
    ) -> io::Result<()> {
        editable(previous)?;
        editable(next)?;
        require_file(verified)?;
        let previous = pack_file(self.directory(), previous, false)?;
        require_file(&previous)?;
        let destination = pack_file(self.directory(), next, true)?;
        if previous != destination {
            move_file(verified, &destination)?;
            return fs::remove_file(previous);
        }
        let mut replacement = AtomicFile::new(&destination)?;
        let mut source = fs::File::open(verified)?;
        io::copy(&mut source, replacement.file())?;
        replacement.commit(&destination)
    }

    /// Removes a regular file from the private copy.
    pub fn delete_upgrade_file(&self, path: &PackPath) -> io::Result<()> {
        editable(path)?;
        let file = pack_file(self.directory(), path, false)?;
        require_file(&file)?;
        fs::remove_file(file)
    }

    /// Retains a displaced user file under the current release's backup directory.
    pub fn backup_upgrade_file(&self, path: &PackPath, release: &str) -> io::Result<()> {
        editable(path)?;
        if !axlauncher_domain::is_portable_directory_name(release) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let file = pack_file(self.directory(), path, false)?;
        require_file(&file)?;
        let directory = ManagedFile::InstancePackBackup.path(self.directory());
        ensure_directory(&directory, true)?;
        let directory = directory.join(release);
        ensure_directory(&directory, true)?;
        let backup = pack_file(&directory, path, true)?;
        move_file(&file, &backup)
    }

    /// Records the new pack lock before the upgraded profile becomes visible.
    pub fn stage_upgrade_pack_lock(&self, profile: &Profile, lock: &PackLock) -> io::Result<()> {
        write_staged_lock(self.directory(), profile, Some(lock)).map_err(io::Error::other)
    }
}

fn editable(path: &PackPath) -> io::Result<()> {
    if path.is_preserved() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Pack upgrades preserve player data.",
        ));
    }
    Ok(())
}

fn pack_file(root: &Path, path: &PackPath, create: bool) -> io::Result<PathBuf> {
    let mut segments = path.as_str().split('/').peekable();
    let mut directory = root.to_owned();
    ensure_directory(&directory, false)?;
    while let Some(segment) = segments.next() {
        directory.push(segment);
        if segments.peek().is_none() {
            return Ok(directory);
        }
        if !ensure_directory(&directory, create)? {
            return Ok(root.join(path.as_str()));
        }
    }
    Err(io::ErrorKind::InvalidInput.into())
}

fn ensure_directory(path: &Path, create: bool) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_dir() && !is_link(&metadata) => Ok(true),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound && create => {
            fs::create_dir(path).map(|()| true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn require_file(path: &Path) -> io::Result<()> {
    optional_file(path)?
        .then_some(())
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

fn optional_file(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_file() && !is_link(&metadata) => Ok(true),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/owners/state/src/profile/upgrade/pack.rs"]
mod tests;
