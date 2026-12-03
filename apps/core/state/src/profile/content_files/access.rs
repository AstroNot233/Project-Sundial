// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Location, removal, and enabled state of an installed mod.

use std::{
    fs,
    path::{Path, PathBuf},
};

use axlauncher_storage::{DataDir, recycle_file, remove_file_permanently};

use super::{
    ContentFileError, ContentFileStamp, ContentRemoval, ModsDirectory, RemovedContent, check_stamp,
    file_error, folders, is_link, lock_profile, recycle_error,
};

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
