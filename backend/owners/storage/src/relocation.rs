// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Whole-workspace relocation with a same-volume rename fast path.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::atomic_file::sync_parent;
use crate::folders::classify_file_removal;
use crate::{DataDir, DataPath, Directory, Document};

mod checkpoint;
mod copy;
mod scan;

pub use scan::{RelocationPhase, RelocationProgress};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelocationOutcome {
    Renamed,
    Copied,
}

/// A selected workspace target can receive a move or be used as it stands.
pub enum WorkspaceDestination {
    Move,
    Switch,
}

/// Opens a selected workspace or creates the default workspace when absent.
pub fn prepare_workspace(data: &mut DataDir, selected: Option<&Path>) -> io::Result<()> {
    if let Some(path) = selected
        && !fs::metadata(path)?.is_dir()
    {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "Expected a workspace directory",
        ));
    }
    data.set_directory(Directory::Workspace, selected)?;
    if selected.is_none() {
        fs::create_dir_all(data.path(DataPath::Workspace))?;
    }
    Ok(())
}

pub fn workspace_destination(path: &Path) -> io::Result<WorkspaceDestination> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if crate::is_real_directory(&metadata) => classify_directory(path),
        Ok(_) => Err(io::ErrorKind::NotADirectory.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(WorkspaceDestination::Move),
        Err(error) => Err(error),
    }
}

fn classify_directory(path: &Path) -> io::Result<WorkspaceDestination> {
    if ["profiles", "meta"]
        .iter()
        .any(|directory| path.join(directory).is_dir())
    {
        return Ok(WorkspaceDestination::Switch);
    }
    if fs::read_dir(path)?.next().transpose()?.is_none() {
        return Ok(WorkspaceDestination::Move);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Choose an empty directory or an existing Axolotl workspace.",
    ))
}

/// Refuses a destination whose parent cannot host the temporary move stage.
pub fn check_workspace_destination_writable(path: &Path) -> io::Result<()> {
    for ancestor in path.ancestors() {
        match fs::metadata(ancestor) {
            Ok(metadata) if metadata.is_dir() => {
                return tempfile::NamedTempFile::new_in(ancestor)?.close();
            }
            Ok(_) => return Err(io::ErrorKind::NotADirectory.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

/// Moves a workspace and reports scanning, copying, verification and publication.
pub fn relocate_tree(
    from: &Path,
    to: &Path,
    mut progress: impl FnMut(RelocationProgress),
    cancel: &AtomicBool,
) -> io::Result<RelocationOutcome> {
    let checkpoint = checkpoint::MoveCheckpoint::new(from, to);
    if let Some(outcome) = checkpoint.published()? {
        if outcome == RelocationOutcome::Copied {
            verify_published_copy(from, to, cancel)?;
        }
        return Ok(outcome);
    }
    validate_paths(from, to)?;
    ensure_destination_parent(to)?;
    validate_destination(to)?;
    check_cancelled(cancel)?;
    checkpoint.record_source()?;
    match rename_to_empty_destination(from, to).map_err(classify_file_removal) {
        Ok(()) => {
            sync_parent(to)?;
            sync_parent(from)?;
            return Ok(RelocationOutcome::Renamed);
        }
        Err(error) if is_cross_volume(&error) => fs::remove_file(checkpoint.marker(from))?,
        Err(error) => {
            if let Err(cleanup) = fs::remove_file(checkpoint.marker(from)) {
                tracing::warn!(%cleanup, "could not remove the unused workspace move receipt");
            }
            return Err(error);
        }
    }
    relocate_across_volumes(from, to, &mut progress, cancel)
}

fn relocate_across_volumes(
    from: &Path,
    to: &Path,
    progress: &mut impl FnMut(RelocationProgress),
    cancel: &AtomicBool,
) -> io::Result<RelocationOutcome> {
    let checkpoint = checkpoint::MoveCheckpoint::new(from, to);
    checkpoint.remove_stale_staging()?;
    let snapshot = scan::Snapshot::read(from, progress, cancel)?;
    ensure_free_space(to, snapshot.bytes())?;
    check_cancelled(cancel)?;
    let staging = tempfile::Builder::new()
        .prefix(&checkpoint.staging_prefix())
        .tempdir_in(to.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    copy::copy(from, staging.path(), &snapshot, progress, cancel)?;
    verify(from, staging.path(), &snapshot, progress, cancel)?;
    check_cancelled(cancel)?;
    checkpoint.record_copy(staging.path())?;
    sync_stage(staging.path(), &snapshot)?;
    publish(staging.path(), to, progress, &snapshot, cancel)?;
    sync_parent(to)?;
    Ok(RelocationOutcome::Copied)
}

fn validate_paths(from: &Path, to: &Path) -> io::Result<()> {
    let source = fs::symlink_metadata(from)?;
    if !crate::is_real_directory(&source) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "The current workspace is not a real directory.",
        ));
    }
    let source = dunce::canonicalize(from)?;
    let target = std::path::absolute(to)?;
    if source == target || source.starts_with(&target) || target.starts_with(&source) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "The workspace destination overlaps the current workspace.",
        ));
    }
    Ok(())
}

fn ensure_destination_parent(to: &Path) -> io::Result<()> {
    let parent = to.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)
}

fn validate_destination(to: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(to) {
        Ok(metadata) if crate::is_real_directory(&metadata) => metadata,
        Ok(_) => return Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if metadata.is_dir() && fs::read_dir(to)?.next().is_none() {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "The workspace destination is not empty.",
    ))
}

fn rename_to_empty_destination(from: &Path, to: &Path) -> io::Result<()> {
    match fs::symlink_metadata(to) {
        Ok(_) => fs::remove_dir(to)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error),
    }
    super::instance_folders::rename_noreplace(from, to)
}

fn is_cross_volume(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::CrossesDevices
        || (cfg!(windows) && error.raw_os_error() == Some(17))
}

fn ensure_free_space(to: &Path, required: u64) -> io::Result<()> {
    let destination = dunce::canonicalize(to.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let disks = sysinfo::Disks::new_with_refreshed_list().map_err(io::Error::other)?;
    let available = disks
        .iter()
        .filter(|disk| destination.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().components().count())
        .map(|disk| disk.available_space())
        .ok_or_else(|| {
            io::Error::other("Could not determine free space for the workspace destination.")
        })?;
    if available < required {
        return Err(io::Error::other(
            "There is not enough free space for the workspace copy.",
        ));
    }
    Ok(())
}

fn verify(
    from: &Path,
    staging: &Path,
    snapshot: &scan::Snapshot,
    progress: &mut impl FnMut(RelocationProgress),
    cancel: &AtomicBool,
) -> io::Result<()> {
    progress(snapshot.progress(RelocationPhase::Verifying, 0, 0));
    let copied = scan::Snapshot::read(staging, &mut |_| {}, cancel)?;
    if copied.entries.len() != snapshot.entries.len() || !snapshot.covered_by(&copied) {
        return Err(io::Error::other("The workspace copy did not verify."));
    }
    copy::verify_files(from, staging, snapshot, cancel)?;
    verify_source(from, snapshot, cancel)?;
    progress(snapshot.progress(
        RelocationPhase::Verifying,
        snapshot.files(),
        snapshot.bytes(),
    ));
    Ok(())
}

fn verify_source(from: &Path, snapshot: &scan::Snapshot, cancel: &AtomicBool) -> io::Result<()> {
    let current = scan::Snapshot::read(from, &mut |_| {}, cancel)?;
    if !snapshot.same_source(&current) {
        return Err(io::Error::other("The workspace changed during relocation."));
    }
    Ok(())
}

fn verify_published_copy(from: &Path, to: &Path, cancel: &AtomicBool) -> io::Result<()> {
    let source = scan::Snapshot::read(from, &mut |_| {}, cancel)?;
    let destination = scan::Snapshot::read(to, &mut |_| {}, cancel)?;
    if !source.covered_by(&destination) {
        return Err(io::Error::other(
            "The old workspace contains data that is missing from the new workspace.",
        ));
    }
    copy::verify_files(from, to, &source, cancel)?;
    verify_source(from, &source, cancel)
}

fn sync_stage(staging: &Path, snapshot: &scan::Snapshot) -> io::Result<()> {
    #[cfg(unix)]
    {
        let directories =
            snapshot.entries.iter().rev().filter_map(|(path, entry)| {
                matches!(entry, scan::Entry::Directory).then_some(path)
            });
        for path in directories {
            fs::File::open(staging.join(path))?.sync_all()?;
        }
        fs::File::open(staging)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _unused = (staging, snapshot);
    Ok(())
}

fn publish(
    staging: &Path,
    to: &Path,
    progress: &mut impl FnMut(RelocationProgress),
    snapshot: &scan::Snapshot,
    cancel: &AtomicBool,
) -> io::Result<()> {
    progress(snapshot.progress(
        RelocationPhase::Publishing,
        snapshot.files(),
        snapshot.bytes(),
    ));
    check_cancelled(cancel)?;
    super::instance_folders::rename_noreplace(staging, to).map_err(classify_file_removal)
}

fn check_cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Workspace relocation was cancelled.",
        ));
    }
    Ok(())
}

/// Removes a publication receipt once the destination is recorded in locations.
pub fn finish_relocation_receipt(from: &Path, to: &Path) -> io::Result<()> {
    let receipt = checkpoint::MoveCheckpoint::new(from, to).marker(to);
    match fs::remove_file(receipt) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// A recovered relocation can only use a destination carrying its receipt.
pub fn workspace_move_published(from: &Path, to: &Path) -> io::Result<bool> {
    checkpoint::MoveCheckpoint::new(from, to)
        .published()
        .map(|outcome| outcome.is_some())
}

/// Removes the source once the saved destination covers all of its remaining data.
pub fn cleanup_relocated_tree(data: &DataDir, from: &Path, to: &Path) -> io::Result<()> {
    if !from.try_exists()? {
        return Ok(());
    }
    let checkpoint = checkpoint::MoveCheckpoint::new(from, to);
    if checkpoint.published()? != Some(RelocationOutcome::Copied) {
        return Err(io::Error::other("The workspace copy receipt is missing."));
    }
    let locations = data.document(Document::Locations);
    fs::File::options()
        .write(true)
        .open(&locations)?
        .sync_all()?;
    sync_parent(&locations)?;
    sync_parent(to)?;
    verify_published_copy(from, to, &AtomicBool::default())?;
    remove_relocated_tree(from)
}

fn remove_relocated_tree(from: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(from) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(classify_file_removal(error)),
    };
    if !crate::is_real_directory(&metadata) {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    fs::remove_dir_all(from).map_err(classify_file_removal)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/storage/src/relocation.rs"]
mod tests;
