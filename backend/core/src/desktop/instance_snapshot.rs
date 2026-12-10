// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;
use std::{fs, io};

use axlauncher_launch::version::{self, VersionError};
use axlauncher_storage::{DirectoryDocument, GameDir, ManagedFile, VersionPath, is_real_directory};

/// The directory and instance file metadata captured before one root scan.
#[derive(Clone, Debug, Default)]
pub struct InstanceDirectorySnapshot(Arc<Option<DirectoryStamp>>);

impl InstanceDirectorySnapshot {
    /// Whether a background result still belongs to the published scan.
    pub fn same_scan(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub(super) fn matches(&self, previous: &Self) -> bool {
        self.0.is_some() && self.0 == previous.0
    }

    pub(super) fn workspace(profiles: &Path) -> Self {
        Self(Arc::new(DirectoryStamp::read(profiles, None).ok()))
    }

    pub(super) fn minecraft(tree: &GameDir) -> Self {
        Self(Arc::new(DirectoryStamp::minecraft(tree).ok()))
    }

    /// Other directories keep their previous stamps until a full scan reads their rows.
    pub(super) fn apply_workspace_entry(&mut self, directory: &Path, stamp: WorkspaceEntryStamp) {
        let Some(DirectoryStamp::Present(_, children)) = Arc::make_mut(&mut self.0) else {
            self.0 = Arc::default();
            return;
        };
        if let Some(previous) = directory
            .file_name()
            .and_then(|name| children.get_mut(name))
        {
            *previous = stamp.0;
        } else {
            self.0 = Arc::default();
        }
    }
}

/// Filesystem metadata for one workspace instance re-read after a commit.
#[derive(Clone)]
pub struct WorkspaceEntryStamp(InstanceStamp);

impl WorkspaceEntryStamp {
    pub(super) fn read(directory: &Path) -> io::Result<Self> {
        let metadata = directory.symlink_metadata()?;
        if !is_real_directory(&metadata) {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        InstanceStamp::read(directory, &metadata, None).map(Self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DirectoryStamp {
    Missing,
    Present(SystemTime, HashMap<OsString, InstanceStamp>),
}

impl DirectoryStamp {
    fn minecraft(tree: &GameDir) -> io::Result<Self> {
        let stamp = Self::read(tree.versions(), Some(tree))?;
        if stamp == Self::Missing && !tree.root().metadata()?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(stamp)
    }

    fn read(path: &Path, tree: Option<&GameDir>) -> io::Result<Self> {
        let Some(metadata) = optional_metadata(path)? else {
            return Ok(Self::Missing);
        };
        if !is_real_directory(&metadata) {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        let children = fs::read_dir(path)?
            .filter_map(|entry| Self::child_stamp(entry, tree).transpose())
            .collect::<io::Result<_>>()?;
        Ok(Self::Present(metadata.modified()?, children))
    }

    fn child_stamp(
        entry: io::Result<fs::DirEntry>,
        tree: Option<&GameDir>,
    ) -> io::Result<Option<(OsString, InstanceStamp)>> {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            return Ok(None);
        }
        let path = entry.path();
        // Windows directory enumeration can return a cached write time.
        let metadata = path.symlink_metadata()?;
        if !is_real_directory(&metadata) {
            return Ok(None);
        }
        let stamp = InstanceStamp::read(&path, &metadata, tree)?;
        Ok(Some((entry.file_name(), stamp)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InstanceStamp {
    modified: SystemTime,
    files: InstanceFiles,
}

impl InstanceStamp {
    fn read(path: &Path, metadata: &fs::Metadata, tree: Option<&GameDir>) -> io::Result<Self> {
        let files = match tree {
            Some(tree) => InstanceFiles::Minecraft {
                version: version_stamp(tree, path.file_name().and_then(OsStr::to_str))?,
                settings: settings_stamp(path)?,
            },
            None => {
                InstanceFiles::Profile(FileStamp::read(&DirectoryDocument::Profile.path(path))?)
            }
        };
        Ok(Self {
            modified: metadata.modified()?,
            files,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum InstanceFiles {
    Profile(Option<FileStamp>),
    Minecraft {
        version: Option<FileStamp>,
        settings: Option<FileStamp>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    modified: SystemTime,
    len: u64,
    file_type: fs::FileType,
}

impl FileStamp {
    fn read(path: &Path) -> io::Result<Option<Self>> {
        optional_metadata(path)?
            .map(Self::from_metadata)
            .transpose()
    }

    fn from_metadata(metadata: fs::Metadata) -> io::Result<Self> {
        Ok(Self {
            modified: metadata.modified()?,
            len: metadata.len(),
            file_type: metadata.file_type(),
        })
    }
}

fn version_stamp(tree: &GameDir, folder: Option<&str>) -> io::Result<Option<FileStamp>> {
    let Some(folder) = folder.filter(|folder| axlauncher_domain::is_version_id(folder)) else {
        return Ok(None);
    };
    let canonical = tree.version_path(folder, VersionPath::Document);
    let stamp = FileStamp::read(&canonical)?;
    if stamp.is_some() {
        return Ok(stamp);
    }
    renamed_folder_version_stamp(tree, folder)
}

#[axlauncher_attributes::compat(
    reason = "Stat non-canonical version JSON in foreign .minecraft folders renamed by external launchers",
    remove_when = "Foreign .minecraft version folders with mismatched JSON filenames are dropped"
)]
fn renamed_folder_version_stamp(tree: &GameDir, folder: &str) -> io::Result<Option<FileStamp>> {
    match version::document_path(tree, folder) {
        Ok(path) => FileStamp::read(&path),
        Err(VersionError::Read { source, .. })
            if !matches!(
                source.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData
            ) =>
        {
            Err(source)
        }
        Err(_) => Ok(None),
    }
}

fn settings_stamp(directory: &Path) -> io::Result<Option<FileStamp>> {
    let path = ManagedFile::MinecraftInstanceSettings.path(directory);
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let Some(metadata) = optional_metadata(parent)? else {
        return Ok(None);
    };
    if !is_real_directory(&metadata) {
        return FileStamp::from_metadata(metadata).map(Some);
    }
    FileStamp::read(&path)
}

fn optional_metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match path.symlink_metadata() {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
