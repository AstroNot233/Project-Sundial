// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{fs, io, io::Write, path::Path};

use axlauncher_domain::pack::PackLock;
use axlauncher_storage::{AtomicFile, ManagedFile};

use super::update::{EditFinalization, edit_field};
use super::{
    DiscoveryError, Profile, ProfileUpdateError, ProfileWriteError, invalid, is_link, read,
};

/// Reads the lock only while the profile names a pack.
pub fn read_pack_lock(directory: &Path) -> Result<Option<PackLock>, DiscoveryError> {
    if !read(directory)?.is_some_and(|profile| profile.pack.is_some()) {
        return Ok(None);
    }
    let path = ManagedFile::InstancePackLock.path(directory);
    let read_error = |source| DiscoveryError::Read {
        path: path.clone(),
        source,
    };
    let metadata = path.symlink_metadata().map_err(read_error)?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err(invalid(&path, "the pack lock must be a regular file"));
    }
    let bytes = fs::read(&path).map_err(read_error)?;
    let lock: PackLock =
        serde_json::from_slice(&bytes).map_err(|source| DiscoveryError::Parse {
            path: path.clone(),
            source,
        })?;
    lock.validate().map_err(|reason| invalid(&path, reason))?;
    Ok(Some(lock))
}

/// Commits the link removal before cleaning up the now-inert lock file.
pub fn unlink_pack(
    directory: &Path,
    expected_id: &str,
    begin_commit: impl FnOnce() -> bool,
) -> Result<Profile, ProfileUpdateError> {
    edit_field(
        directory,
        expected_id,
        begin_commit,
        EditFinalization::RemovePackLock,
        |profile, document| {
            profile.pack = None;
            if let Some(fields) = document.as_object_mut() {
                fields.remove("pack");
            }
            Ok(())
        },
    )
}

pub(super) fn remove_lock(directory: &Path) -> Result<(), ProfileUpdateError> {
    let path = ManagedFile::InstancePackLock.path(directory);
    remove_file(&path).map_err(|source| ProfileUpdateError::PackLockCleanup { path, source })
}

pub(super) fn write_staged_lock(
    directory: &Path,
    profile: &Profile,
    lock: Option<&PackLock>,
) -> Result<(), ProfileWriteError> {
    let path = ManagedFile::InstancePackLock.path(directory);
    let result = match (profile.pack.is_some(), lock) {
        (true, Some(lock)) => {
            lock.validate()
                .map_err(|reason| ProfileWriteError::Invalid {
                    reason: reason.into(),
                })?;
            write_lock(&path, lock)
        }
        (false, None) => remove_file(&path),
        _ => {
            return Err(ProfileWriteError::Invalid {
                reason: "a staged pack link and lock must be published together".into(),
            });
        }
    };
    result.map_err(|source| ProfileWriteError::Write { path, source })
}

fn write_lock(path: &Path, lock: &PackLock) -> io::Result<()> {
    let mut staging = AtomicFile::new(path)?;
    staging
        .file()
        .write_all(&serde_json::to_vec_pretty(lock)?)?;
    staging.commit(path)
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/state/src/profile/pack.rs"]
mod tests;
