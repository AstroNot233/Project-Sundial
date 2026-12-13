// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Filesystem and cache primitives.

#[cfg(test)]
#[path = "../../../../tests/support/marked_child.rs"]
mod marked_child;

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_spi::{Storage, StorageError};

mod atomic_file;
pub use atomic_file::AtomicFile;
mod credentials;
pub use credentials::{CURSEFORGE_API_KEY, SystemCredentials, sanitize_child_environment};
mod device_user;
pub use device_user::DeviceUserId;
mod folders;
pub use folders::{
    FolderRemoval, is_real_directory, move_file, open_folder, recycle_file,
    remove_file_permanently, remove_folder,
};
mod instance_files;
mod instance_folders;
pub use instance_files::{
    DiagnosticDirectory, InstanceFileBlocker, InstanceFiles, InstanceTree, TreeFile,
};
mod game_marker;
mod relocation;
pub use game_marker::{GameMarker, workspace_games_running};
mod workspace_use;
pub use instance_folders::{
    InstanceFolderSnapshot, MinecraftStaging, copy_instance_folder, instance_move_is_active,
    is_reserved_instance_directory, move_instance_folder, reserve_instance_move, stage_instance,
};
pub use relocation::{
    RelocationOutcome, RelocationPhase, RelocationProgress, WorkspaceDestination,
    check_workspace_destination_writable, cleanup_relocated_tree, finish_relocation_receipt,
    prepare_workspace, relocate_tree, workspace_destination, workspace_move_published,
};
pub use workspace_use::{WorkspaceAccess, lock_workspace};

/// Opens an existing file for sequential verification.
pub fn open_for_read(path: &Path) -> io::Result<fs::File> {
    fs::File::open(path)
}

/// Removes a disposable SQLite database and its journal files if present.
pub fn remove_database_files(path: &Path) -> io::Result<()> {
    for suffix in ["-wal", "-shm", "-journal", ""] {
        let mut file = path.as_os_str().to_owned();
        file.push(suffix);
        match fs::remove_file(file) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

mod console_log;
/// A platform directory a caller-owned save dialog can start from.
pub fn user_directory() -> io::Result<PathBuf> {
    let directory = dirs::download_dir()
        .or_else(dirs::document_dir)
        .or_else(dirs::home_dir)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Cannot determine the system home directory.",
            )
        })?;
    std::path::absolute(directory)
}

pub use console_log::open_instance_console_log;

pub use axlauncher_storage_layout::{
    AssetPath, ContentWriterLock, DataDir, DataPath, Directory, DirectoryDocument, Document,
    GameAccess, GameDir, GameLayout, LockError, ManagedFile, RunMode, ScratchSpace, VersionPath,
};
mod java_paths;
#[cfg(windows)]
pub use java_paths::WindowsJavaPaths;
pub use java_paths::java_search_roots;
mod host_identity;
mod memory;
pub use axlauncher_storage_layout::processor_marker;
pub use host_identity::{HostIdentity, host_identity, processor_name};
pub use memory::PhysicalMemory;
mod worker_library;
pub use worker_library::WorkerLibrary;

/// A persistent cache directory for the outputs of a single download test batch.
pub fn new_download_debug_batch(data: &DataDir) -> io::Result<PathBuf> {
    let batches = data.path(DataPath::Cache).join("download-debug-batches");
    fs::create_dir_all(&batches)?;
    tempfile::Builder::new()
        .prefix("batch-")
        .tempdir_in(batches)
        .map(tempfile::TempDir::keep)
}

/// The physical filesystem path in the ordinary spelling accepted by Java.
pub fn canonical_game_path(path: &Path) -> io::Result<PathBuf> {
    dunce::canonicalize(path)
}

pub use axlauncher_storage_layout::{portable::rebase, startup::launcher_executable};

/// Replaces `path` with `bytes` by writing a sibling temporary file and renaming
/// it over the target.
///
/// A half-written settings file is worse than no file: the next start would
/// read a truncated document. `fs::rename` replaces an existing target on every
/// platform this project targets, so a reader sees either the old document or
/// the new one.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let started = std::time::Instant::now();
    let _span = tracing::info_span!("storage.write_atomic", bytes = bytes.len()).entered();
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "path has no parent directory")
    })?;
    fs::create_dir_all(parent)?;

    let mut temporary: OsString = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);

    fs::write(&temporary, bytes)?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        tracing::warn!(
            outcome = "failure",
            duration_us = started.elapsed().as_micros() as u64,
            "atomic write failed"
        );
        return Err(error);
    }
    tracing::info!(
        outcome = "success",
        duration_us = started.elapsed().as_micros() as u64,
        "atomic write committed"
    );
    Ok(())
}

/// Stores blobs under a caller-supplied root.
#[derive(Debug)]
pub struct RootedStorage {
    root: PathBuf,
}

impl RootedStorage {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl Storage for RootedStorage {
    fn read(&self, path: &str) -> Result<Vec<u8>, StorageError> {
        std::fs::read(self.root.join(path))
            .map_err(|error| StorageError::NotFound(error.to_string()))
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), StorageError> {
        let target = self.root.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| StorageError::Denied(error.to_string()))?;
        }
        std::fs::write(&target, bytes).map_err(|error| StorageError::Denied(error.to_string()))
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/storage/src/lib.rs"]
mod tests;
