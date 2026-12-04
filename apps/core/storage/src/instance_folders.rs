// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Folder publication and the namespaces shared with the profiles directory.

use std::path::{Path, PathBuf};
use std::{fs, io};

use axlauncher_storage_layout::{ManagedFile, PROFILE_LOCK_PREFIX, STAGING_PREFIX, stage_instance};
use tempfile::NamedTempFile;

const MOVE_LOCK_EXTENSION: &str = "move-lock";

/// The private staging area owns its temporary directories until publication finishes.
pub struct MinecraftStaging(tempfile::TempDir);

impl MinecraftStaging {
    pub fn new(root: &Path, name: &str) -> io::Result<Self> {
        if Path::new(name)
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            != Some(name)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (temporary, _) = stage_instance(&ManagedFile::MinecraftStaging.path(root))?;
        fs::create_dir(ManagedFile::MinecraftStagedFolder(name).path(temporary.path()))?;
        fs::create_dir(ManagedFile::MinecraftStagedInputs.path(temporary.path()))?;
        Ok(Self(temporary))
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

/// Identifies names reserved for the launcher's lock and staging directories.
pub fn is_reserved_instance_directory(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with(PROFILE_LOCK_PREFIX) || name.starts_with(STAGING_PREFIX)
}

/// Keeps a holding path out of discovery until the returned lock is released.
pub fn reserve_instance_move(directory: &Path) -> io::Result<(PathBuf, NamedTempFile)> {
    let parent = directory.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let suffix = format!(".{MOVE_LOCK_EXTENSION}");
    let lock = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .suffix(&suffix)
        .tempfile_in(parent)?;
    lock.as_file().lock()?;
    Ok((lock.path().with_extension(""), lock))
}

/// A folder restored from trash can be discovered after its holding lock is released.
pub fn instance_move_is_active(directory: &Path) -> io::Result<bool> {
    let holding_name = directory
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(STAGING_PREFIX));
    if !holding_name {
        return Ok(false);
    }
    let lock = directory.with_extension(MOVE_LOCK_EXTENSION);
    let file = match fs::File::open(lock) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return directory.try_exists().map(|exists| !exists);
        }
        Err(error) => return Err(error),
    };
    match file.try_lock_shared() {
        Err(fs::TryLockError::WouldBlock) => Ok(true),
        Err(fs::TryLockError::Error(error)) => Err(error),
        Ok(()) => directory.try_exists().map(|exists| !exists),
    }
}

/// An existing destination stays intact, including an empty directory.
pub fn move_instance_folder(directory: &Path, destination: &Path) -> io::Result<()> {
    rename_noreplace(directory, destination)
}

pub(super) fn rename_noreplace(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};

        renameat_with(CWD, source, CWD, destination, RenameFlags::NOREPLACE)?;
        Ok(())
    }
    #[cfg(windows)]
    {
        atomicwrites::move_atomic(&shell_path(source)?, &shell_path(destination)?)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (source, destination);
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(windows)]
fn shell_path(path: &Path) -> io::Result<PathBuf> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    // Resolve the parent for Windows long paths, leaving the final entry
    // unresolved so a substituted junction can never move its target.
    Ok(parent.canonicalize()?.join(name))
}
