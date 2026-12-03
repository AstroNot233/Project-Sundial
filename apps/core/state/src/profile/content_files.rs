// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

use axlauncher_domain::is_portable_directory_name;
use axlauncher_storage::{
    DataDir, Document, ManagedFile, move_file, recycle_file, remove_file_permanently,
};

use super::{ResourceKind, ToggleState, folders, is_link, relative_path, toggle_state};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentFileStamp {
    pub size: u64,
    pub modified: SystemTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentRemoval {
    Recycle,
    Permanent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovedContent {
    Recycled,
    PermanentlyDeleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupOutcome {
    Recycled,
    PermanentlyDeleted,
    Kept { file_name: String },
}

pub struct ContentReplacement<'a> {
    pub old_relative_path: &'a str,
    pub expected: ContentFileStamp,
    pub staged: &'a Path,
    pub new_file_name: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplacedContent {
    pub relative_path: String,
    pub backup: BackupOutcome,
}

/// A same-filesystem work directory for one replacement download.
pub struct ContentStage(tempfile::TempDir);

impl ContentStage {
    pub(super) fn new_in(directory: &Path) -> io::Result<Self> {
        tempfile::tempdir_in(directory).map(Self)
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

/// Reserves an operation directory under the current instance's staging root.
pub fn stage_content(
    paths: &DataDir,
    directory: &Path,
    id: &str,
) -> Result<ContentStage, ContentFileError> {
    let (directory, _lock) = lock_profile(paths, directory, id)?;
    let root = ManagedFile::InstanceContentStaging.path(&directory);
    match fs::create_dir(&root) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            require_directory(&root).map_err(staging_error)?
        }
        Err(error) => return Err(file_error(error)),
    }
    Ok(ContentStage::new_in(&root)?)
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

/// An existing mod file or its containing mods directory in the selected instance.
pub fn content_location(
    paths: &DataDir,
    directory: &Path,
    id: &str,
    relative: Option<&str>,
) -> Result<PathBuf, ContentFileError> {
    let directory = folders::current_directory(paths, directory, id)
        .map_err(|_| ContentFileError::InstanceChanged)?;
    let mods = ModsDirectory::new(&directory)?;
    let Some(relative) = relative else {
        return Ok(mods.path);
    };
    let (name, _) = mods.mod_file(relative)?;
    let path = mods.path.join(name);
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err(ContentFileError::InvalidPath);
    }
    Ok(path)
}

/// Removes one unchanged mod under the selected profile's writer lock.
pub fn remove_content(
    paths: &DataDir,
    directory: &Path,
    id: &str,
    relative_path: &str,
    expected: ContentFileStamp,
    removal: ContentRemoval,
) -> Result<RemovedContent, ContentFileError> {
    let (directory, _lock) = lock_profile(paths, directory, id)?;
    let mods = ModsDirectory::new(&directory)?;
    let (name, _) = mods.mod_file(relative_path)?;
    let path = mods.path.join(name);
    check_stamp(&path, expected)?;
    match removal {
        ContentRemoval::Recycle => recycle_file(&path)
            .map(|()| RemovedContent::Recycled)
            .map_err(recycle_error),
        ContentRemoval::Permanent => remove_file_permanently(&path)
            .map(|()| RemovedContent::PermanentlyDeleted)
            .map_err(file_error),
    }
}

/// Applies the requested enabled state by renaming an unchanged mod in place.
pub fn set_content_enabled(
    paths: &DataDir,
    directory: &Path,
    id: &str,
    relative_path: &str,
    expected: ContentFileStamp,
    enabled: bool,
) -> Result<(), ContentFileError> {
    let (directory, _lock) = lock_profile(paths, directory, id)?;
    let mods = ModsDirectory::new(&directory)?;
    let (name, state) = mods.mod_file(relative_path)?;
    let source = mods.path.join(name);
    check_stamp(&source, expected)?;
    if state.enabled == enabled {
        return Ok(());
    }
    mods.toggle(name, state)
}

/// Publishes a verified staged file and recycles the previous version.
pub fn replace_content(
    paths: &DataDir,
    directory: &Path,
    id: &str,
    request: ContentReplacement<'_>,
) -> Result<ReplacedContent, ContentFileError> {
    replace_with(paths, directory, id, request, recycle_file)
}

fn replace_with(
    paths: &DataDir,
    original_directory: &Path,
    id: &str,
    request: ContentReplacement<'_>,
    recycle: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<ReplacedContent, ContentFileError> {
    let (directory, _lock) = lock_profile(paths, original_directory, id)?;
    let mods = ModsDirectory::new(&directory)?;
    let (old_name, old_state) = mods.mod_file(request.old_relative_path)?;
    let new_path = mods.replacement_path(request.new_file_name, old_state.enabled)?;
    let (new_name, _) = mods.mod_file(&new_path)?;
    let old = mods.path.join(old_name);
    check_stamp(&old, request.expected)?;
    let staged = staged_file(original_directory, &directory, request.staged)?;
    mods.check_collision(old_name, new_name)?;
    let backup = ManagedFile::ReplacedContent {
        file_name: old_name,
    }
    .path(&mods.path);
    promote(&old, &staged, &mods.path.join(new_name), &backup)?;

    Ok(ReplacedContent {
        relative_path: new_path,
        backup: cleanup_backup(&backup, recycle),
    })
}

fn lock_profile(
    paths: &DataDir,
    directory: &Path,
    id: &str,
) -> Result<(PathBuf, fs::File), ContentFileError> {
    let directory = folders::current_directory(paths, directory, id)
        .map_err(|_| ContentFileError::InstanceChanged)?;
    let lock = Document::Profile
        .lock(&directory)
        .map_err(io::Error::from)?;
    folders::check_identity(&directory, id).map_err(|_| ContentFileError::InstanceChanged)?;
    Ok((directory, lock))
}

pub(super) struct ModsDirectory {
    path: PathBuf,
}

impl ModsDirectory {
    pub(super) fn new(directory: &Path) -> Result<Self, ContentFileError> {
        let path = ManagedFile::InstanceMods.path(directory);
        require_directory(&path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => ContentFileError::Changed,
            io::ErrorKind::InvalidInput => ContentFileError::InvalidPath,
            _ => error.into(),
        })?;
        Ok(Self { path })
    }

    fn name(&self) -> &str {
        self.path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("managed mods directory name")
    }

    pub(super) fn file_path(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    pub(super) fn mod_file<'a>(
        &self,
        path: &'a str,
    ) -> Result<(&'a str, ToggleState), ContentFileError> {
        let (folder, leaf) = path.split_once('/').ok_or(ContentFileError::InvalidPath)?;
        if folder != self.name() || leaf.contains('/') || !relative_path(path) {
            return Err(ContentFileError::InvalidPath);
        }
        let state = toggle_state(ResourceKind::Mod, path).ok_or(ContentFileError::InvalidPath)?;
        Ok((leaf, state))
    }

    pub(super) fn replacement_path(
        &self,
        name: &str,
        enabled: bool,
    ) -> Result<String, ContentFileError> {
        if !is_enabled_mod_filename(name) {
            return Err(ContentFileError::InvalidPath);
        }
        let path = format!("{}/{name}", self.name());
        let (_, state) = self.mod_file(&path)?;
        Ok(if enabled { path } else { state.counterpart })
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
        let (target, _) = self.mod_file(&state.counterpart)?;
        self.check_collision(name, target)?;
        move_file(&self.file_path(name), &self.file_path(target)).map_err(file_error)
    }
}

/// A replacement must be a portable filename for an enabled mod archive.
pub fn is_enabled_mod_filename(name: &str) -> bool {
    is_portable_directory_name(name)
        && toggle_state(ResourceKind::Mod, name).is_some_and(|state| state.enabled)
}

fn check_stamp(path: &Path, expected: ContentFileStamp) -> Result<(), ContentFileError> {
    let metadata = fs::symlink_metadata(path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => ContentFileError::Changed,
        _ => file_error(error),
    })?;
    if !metadata.is_file()
        || is_link(&metadata)
        || metadata.len() != expected.size
        || metadata.modified().ok() != Some(expected.modified)
    {
        return Err(ContentFileError::Changed);
    }
    Ok(())
}

fn require_directory(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn staged_file(
    original: &Path,
    directory: &Path,
    staged: &Path,
) -> Result<PathBuf, ContentFileError> {
    let relative = staged
        .strip_prefix(ManagedFile::InstanceContentStaging.path(directory))
        .or_else(|_| staged.strip_prefix(ManagedFile::InstanceContentStaging.path(original)))
        .map_err(|_| ContentFileError::InvalidPath)?;
    let mut components = relative.components();
    let (Some(Component::Normal(job)), Some(Component::Normal(name)), None) =
        (components.next(), components.next(), components.next())
    else {
        return Err(ContentFileError::InvalidPath);
    };
    let root = ManagedFile::InstanceContentStaging.path(directory);
    let job = root.join(job);
    require_directory(&root)
        .and_then(|()| require_directory(&job))
        .map_err(staging_error)?;
    let path = job.join(name);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.is_file() || is_link(&metadata) => {
            Err(ContentFileError::InvalidPath)
        }
        Ok(_) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path),
        Err(error) => Err(file_error(error)),
    }
}

fn staging_error(error: io::Error) -> ContentFileError {
    if error.kind() == io::ErrorKind::InvalidInput {
        return ContentFileError::InvalidPath;
    }
    file_error(error)
}

pub(super) fn promote(
    old: &Path,
    staged: &Path,
    target: &Path,
    backup: &Path,
) -> Result<(), ContentFileError> {
    move_file(old, backup).map_err(file_error)?;
    let Err(error) = move_file(staged, target) else {
        return Ok(());
    };
    if let Err(restore) = move_file(backup, old) {
        return Err(io::Error::other(format!(
            "{error}. The previous version is still at {} because restoring it failed: {restore}",
            backup.display(),
        ))
        .into());
    }
    Err(file_error(error))
}

fn cleanup_backup(backup: &Path, recycle: impl FnOnce(&Path) -> io::Result<()>) -> BackupOutcome {
    match recycle(backup) {
        Ok(()) => BackupOutcome::Recycled,
        Err(error)
            if error.kind() == io::ErrorKind::Unsupported
                && remove_file_permanently(backup).is_ok() =>
        {
            BackupOutcome::PermanentlyDeleted
        }
        Err(_) => BackupOutcome::Kept {
            file_name: backup
                .file_name()
                .expect("backup file name")
                .to_string_lossy()
                .into_owned(),
        },
    }
}

fn recycle_error(error: io::Error) -> ContentFileError {
    if error.kind() == io::ErrorKind::Unsupported {
        return ContentFileError::RecycleUnsupported;
    }
    file_error(error)
}

fn file_error(error: io::Error) -> ContentFileError {
    match error.kind() {
        io::ErrorKind::ResourceBusy => ContentFileError::InUse,
        io::ErrorKind::AlreadyExists => ContentFileError::TargetExists,
        _ => error.into(),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/state/src/profile/content_files.rs"]
mod tests;
