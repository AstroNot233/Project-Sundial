// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Capability-based access to the launcher's log root.
//!
//! A retained [`Dir`] handle is the only authority used for module
//! directories and log files. Path strings are kept for diagnostics and the
//! active-file registry, never for filesystem operations.

use std::io;
use std::path::{Path, PathBuf};

use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt as _, OpenOptionsFollowExt};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, File, Metadata, OpenOptions};

/// A retained handle to the logs root and its absolute path.
pub(crate) struct LogRoot {
    directory: Dir,
    path: PathBuf,
}

/// The result of opening one allowlisted module directory.
pub(crate) enum ModuleDir {
    Missing,
    Directory(Dir),
    Redirected,
}

impl LogRoot {
    /// Opens an existing root without following a final symlink or reparse point.
    pub fn open(path: &Path) -> io::Result<Option<Self>> {
        let path = absolute(path);
        Ok(open_root(&path)?.map(|directory| Self { directory, path }))
    }

    /// A missing root is created before its retained handle is returned.
    pub fn ensure(path: &Path) -> io::Result<Self> {
        let path = absolute(path);
        match Self::open(&path)? {
            Some(root) if root.is_current()? => Ok(root),
            Some(root) => root.ensure_current(),
            None => {
                std::fs::create_dir_all(&path)?;
                Self::open(&path)?
                    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "log root missing"))
            }
        }
    }

    fn is_current(&self) -> io::Result<bool> {
        Ok(self.directory.symlink_metadata(".")?.ino() == self.directory.dir_metadata()?.ino())
    }

    fn ensure_current(&self) -> io::Result<Self> {
        std::fs::create_dir_all(&self.path)?;
        Self::open(&self.path)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "log root missing"))
    }

    /// Opens one module directory relative to the retained root.
    pub fn open_module(&self, module: &str) -> io::Result<ModuleDir> {
        let metadata = match self.directory.symlink_metadata(module) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(ModuleDir::Missing);
            }
            Err(error) => return Err(error),
        };
        if is_redirect(&metadata) {
            return Ok(ModuleDir::Redirected);
        }
        match self.directory.open_dir_nofollow(module) {
            Ok(directory) => Ok(ModuleDir::Directory(directory)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(ModuleDir::Missing),
            Err(error) if is_not_directory(&error) => Ok(ModuleDir::Redirected),
            Err(error) => Err(error),
        }
    }

    /// One module directory is created if needed before its handle is returned.
    pub fn ensure_module(&self, module: &str) -> io::Result<Dir> {
        match self.directory.create_dir(module) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        self.directory.open_dir_nofollow(module)
    }

    /// A path for the active-file identity of one daily file.
    pub fn file_path(&self, module: &str, name: &str) -> PathBuf {
        self.path.join(module).join(name)
    }
}

/// Opens a daily log entry without following a final symlink or reparse point.
pub(crate) fn open_log_file(directory: &Dir, name: &str) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .append(true)
        .create(true)
        .follow(FollowSymlinks::No);
    let file = directory.open_with(name, &options)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() > 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "log entry is not an exclusively linked regular file",
        ));
    }
    Ok(file)
}

fn open_root(path: &Path) -> io::Result<Option<Dir>> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Dir::open_ambient_dir(path, ambient_authority()).map(Some);
    };
    let parent = Dir::open_ambient_dir(parent, ambient_authority())?;
    match parent.open_dir_nofollow(name) {
        Ok(directory) => Ok(Some(directory)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn is_redirect(metadata: &Metadata) -> bool {
    metadata.file_type().is_symlink() || !metadata.is_dir()
}

fn is_not_directory(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotADirectory | io::ErrorKind::PermissionDenied
    ) || matches!(
        error.raw_os_error(),
        Some(5 | 20 | 32 | 33 | 40 | 267 | 4390)
    )
}
