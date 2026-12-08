// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{AtomicFile, ManagedFile, is_real_directory, move_file};

/// File operations relative to a validated instance directory.
pub struct InstanceFiles<'a>(&'a Path);

impl<'a> InstanceFiles<'a> {
    pub fn new(directory: &'a Path) -> Self {
        Self(directory)
    }

    /// Reads a regular file without traversing links in the instance.
    pub fn read(&self, path: &str) -> io::Result<Option<PathBuf>> {
        let file = pack_file(self.0, path, false)?;
        Ok(optional_file(&file)?.then_some(file))
    }

    /// Copies a verified file to a vacant path on the instance's filesystem.
    pub fn install(&self, path: &str, verified: &Path) -> io::Result<()> {
        let destination = pack_file(self.0, path, true)?;
        write_verified(verified, &destination, false)
    }

    /// Promotes verified bytes and removes the previous filename if it changed.
    pub fn replace(&self, previous: &str, next: &str, verified: &Path) -> io::Result<()> {
        let previous = pack_file(self.0, previous, false)?;
        require_file(&previous)?;
        let destination = pack_file(self.0, next, true)?;
        let same_path = previous == destination;
        write_verified(verified, &destination, same_path)?;
        if !same_path {
            fs::remove_file(previous)?;
        }
        Ok(())
    }

    /// Removes an existing regular file from the instance.
    pub fn remove(&self, path: &str) -> io::Result<()> {
        let file = pack_file(self.0, path, false)?;
        require_file(&file)?;
        fs::remove_file(file)
    }

    /// Moves a displaced file into an instance's pack backup directory.
    pub fn backup(&self, path: &str, release: &str) -> io::Result<()> {
        let file = pack_file(self.0, path, false)?;
        require_file(&file)?;
        let directory = ManagedFile::InstancePackBackup.path(self.0);
        ensure_directory(&directory, true)?;
        let relative = format!("{release}/{path}");
        let backup = pack_file(&directory, &relative, true)?;
        move_file(&file, &backup)
    }

    /// Moves a regular file to a vacant relative path within the instance.
    pub fn rename(&self, previous: &str, next: &str) -> io::Result<()> {
        let previous = pack_file(self.0, previous, false)?;
        require_file(&previous)?;
        let next = pack_file(self.0, next, true)?;
        move_file(&previous, &next)
    }
}

fn write_verified(verified: &Path, destination: &Path, replace: bool) -> io::Result<()> {
    require_file(verified)?;
    let mut source = fs::File::open(verified)?;
    let mut file = AtomicFile::new(destination)?;
    io::copy(&mut source, file.file())?;
    if replace {
        file.commit(destination)
    } else {
        file.commit_new(destination)
    }
}

fn pack_file(root: &Path, path: &str, create: bool) -> io::Result<PathBuf> {
    if path.contains(['\\', ':'])
        || path
            .split('/')
            .any(|segment| matches!(segment, "" | "." | "..") || segment.ends_with(['.', ' ']))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut segments = path.split('/').peekable();
    let mut directory = root.to_owned();
    ensure_directory(&directory, false)?;
    while let Some(segment) = segments.next() {
        directory.push(segment);
        if segments.peek().is_none() {
            return Ok(directory);
        }
        if !ensure_directory(&directory, create)? {
            return Ok(root.join(path));
        }
    }
    Err(io::ErrorKind::InvalidInput.into())
}

fn ensure_directory(path: &Path, create: bool) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(metadata) if is_real_directory(&metadata) => Ok(true),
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
        Ok(metadata)
            if metadata.is_file()
                && !axlauncher_storage_layout::portable::is_reparse_point(&metadata) =>
        {
            Ok(true)
        }
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/storage/src/instance_files.rs"]
mod tests;
