// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Capability-based access to the launcher's log root.
//!
//! A retained [`Dir`] handle is the only authority used for module
//! directories and log files.

use std::io;
use std::path::Path;

use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt as _, OpenOptionsFollowExt};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, File, Metadata, OpenOptions};

/// Identifies a filesystem entry across renames and path aliases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct FileIdentity {
    device: u64,
    inode: u64,
}

impl FileIdentity {
    pub fn from_metadata(metadata: &Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
        }
    }
}

/// A retained handle to the logs root.
pub(crate) struct LogRoot(Dir);

/// The result of opening one allowlisted module directory.
pub(crate) enum ModuleDir {
    Missing,
    Directory(Dir),
    Redirected,
}

impl LogRoot {
    /// Opens an existing root without following a final symlink or reparse point.
    pub fn open(path: &Path) -> io::Result<Option<Self>> {
        let path = std::path::absolute(path)?;
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Dir::open_ambient_dir(&path, ambient_authority())
                .map(Self)
                .map(Some);
        };
        let parent = match Dir::open_ambient_dir(parent, ambient_authority()) {
            Ok(parent) => parent,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        match open_directory(&parent, Path::new(name))? {
            ModuleDir::Directory(directory) => Ok(Some(Self(directory))),
            ModuleDir::Missing => Ok(None),
            ModuleDir::Redirected => Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                "log root must be a real directory",
            )),
        }
    }

    /// A missing root is created before its retained handle is returned.
    pub fn ensure(path: &Path) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        if let Some(root) = Self::open(&path)? {
            return Ok(root);
        }
        std::fs::create_dir_all(&path)?;
        Self::open(&path)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "log root missing"))
    }

    /// Reports whether the kernel has removed this retained directory.
    pub fn is_removed(&self) -> io::Result<bool> {
        Ok(self.0.dir_metadata()?.nlink() == 0)
    }

    /// Opens one module directory relative to the retained root.
    pub fn open_module(&self, module: &str) -> io::Result<ModuleDir> {
        open_directory(&self.0, Path::new(module))
    }

    /// One module directory is created if needed before its handle is returned.
    pub fn ensure_module(&self, module: &str) -> io::Result<Dir> {
        match self.0.create_dir(module) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        match self.open_module(module)? {
            ModuleDir::Directory(directory) => Ok(directory),
            ModuleDir::Missing => Err(io::Error::new(
                io::ErrorKind::NotFound,
                "log module directory missing",
            )),
            ModuleDir::Redirected => Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                "log module must be a real directory",
            )),
        }
    }
}

fn open_directory(parent: &Dir, name: &Path) -> io::Result<ModuleDir> {
    let metadata = match parent.symlink_metadata(name) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(ModuleDir::Missing),
        Err(error) => return Err(error),
    };
    if is_link(&metadata) || !metadata.is_dir() {
        return Ok(ModuleDir::Redirected);
    }
    let directory = match parent.open_dir_nofollow(name) {
        Ok(directory) => directory,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(ModuleDir::Missing),
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => {
            return Ok(ModuleDir::Redirected);
        }
        Err(error) => return Err(error),
    };
    if is_link(&directory.dir_metadata()?) {
        return Ok(ModuleDir::Redirected);
    }
    Ok(ModuleDir::Directory(directory))
}

/// Opens a daily log entry without following a final symlink or reparse point.
pub(crate) fn open_log_file(directory: &Dir, name: &str) -> io::Result<(File, FileIdentity)> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .append(true)
        .create(true)
        .follow(FollowSymlinks::No);
    let file = directory.open_with(name, &options)?;
    let metadata = file.metadata()?;
    if is_link(&metadata) || !metadata.is_file() || metadata.nlink() != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "log entry is not an exclusively linked regular file",
        ));
    }
    Ok((file, FileIdentity::from_metadata(&metadata)))
}

/// Identifies entries that may redirect access through the filesystem.
#[cfg(windows)]
pub(crate) fn is_link(metadata: &Metadata) -> bool {
    use cap_std::fs::MetadataExt as _;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
pub(crate) fn is_link(metadata: &Metadata) -> bool {
    metadata.is_symlink()
}
