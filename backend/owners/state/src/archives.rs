// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! L1 archive registration and the L2 archive identity document.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_storage::{DataDir, Document, directory_id, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::document::{self, Existing};

mod registry;
pub use registry::{ArchiveMode, ArchiveRegistration, ArchiveRegistry};
use registry::{read_registry, reconcile, write_registry};

/// The archive document schema this build writes.
pub const ARCHIVE_SCHEMA_VERSION: u32 = 1;
/// The archive registry schema this build writes.
pub const ARCHIVES_SCHEMA_VERSION: u32 = 1;

const DEFAULT_ARCHIVE_NAME: &str = "Default";

/// The L2 archive description stored under `.axolotl/archive.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveDocument {
    pub schema_version: u32,
    pub archive_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_account: Option<String>,
    #[serde(flatten, default)]
    pub extra: Map<String, Value>,
}

/// How the current archive now appears in the L1 registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveOutcome {
    Registered,
    Unchanged,
    Moved,
    Copied,
}

/// The archive prepared for startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedArchive {
    pub archive_id: String,
    pub selected_account: Option<String>,
    pub outcome: ArchiveOutcome,
}

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot parse {path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("cannot determine the launcher executable: {0}")]
    Executable(#[source] io::Error),
    #[error("{path} uses archive schema {found}; this build writes {expected}")]
    RefusedSchema {
        path: PathBuf,
        found: u32,
        expected: u32,
    },
    #[error("{path} is unreadable; refusing to replace it")]
    RefusedUnreadable { path: PathBuf },
    #[error("{path} contains an invalid archive id")]
    InvalidId { path: PathBuf },
    #[error("{path} registers archive {archive_id} more than once")]
    DuplicateRegistration { path: PathBuf, archive_id: String },
    #[error(transparent)]
    Lock(#[from] axlauncher_storage::LockError),
}

impl PreparedArchive {
    /// The L3 directory name for the selected Minecraft account.
    pub fn account_root(&self, data: &DataDir) -> Option<PathBuf> {
        self.selected_account.as_ref().and_then(|id| {
            let root = data.layers().archive().join(id);
            root.is_dir().then_some(root)
        })
    }
}

/// Startup resolution for the active L2 archive and its L1 registration.
pub fn prepare(data: &DataDir) -> Result<PreparedArchive, ArchiveError> {
    let archive_root = data.layers().archive();
    let archive_lock = Document::Archive.lock(archive_root)?;
    let mut archive = read_or_create_archive_unlocked(archive_root, data.run_mode().into())?;

    let device_root = data.layers().device_user();
    let registry_path = Document::Archives.path(device_root);
    let registry_lock = Document::Archives.lock(device_root)?;
    let mut registry = read_registry(&registry_path)?;
    let executable = executable_path()?;
    let outcome = reconcile(
        &mut registry,
        &mut archive,
        archive_root,
        &executable,
        data.run_mode().into(),
    )?;
    if matches!(outcome, ArchiveOutcome::Copied) {
        write_archive(archive_root, &archive)?;
    }
    if !matches!(outcome, ArchiveOutcome::Unchanged) {
        write_registry(&registry_path, &registry)?;
    }
    drop(registry_lock);
    drop(archive_lock);
    Ok(PreparedArchive {
        archive_id: archive.archive_id,
        selected_account: archive.selected_account,
        outcome,
    })
}

/// Reads the active archive without creating or reconciling it.
pub fn read(archive_root: &Path) -> Result<Option<ArchiveDocument>, ArchiveError> {
    let _lock = Document::Archive.lock(archive_root)?;
    read_archive_unlocked(archive_root)
}

/// The selected Minecraft account is written to the active archive.
pub fn set_selected_account(
    archive_root: &Path,
    selected_account: Option<String>,
) -> Result<(), ArchiveError> {
    let _lock = Document::Archive.lock(archive_root)?;
    let mut archive = read_or_create_archive_unlocked(archive_root, ArchiveMode::Installed)?;
    if archive.selected_account == selected_account {
        return Ok(());
    }
    archive.selected_account = selected_account;
    write_archive(archive_root, &archive)
}

fn read_or_create_archive_unlocked(
    archive_root: &Path,
    mode: ArchiveMode,
) -> Result<ArchiveDocument, ArchiveError> {
    match read_archive_unlocked(archive_root)? {
        Some(archive) => Ok(archive),
        None => {
            let archive = ArchiveDocument {
                schema_version: ARCHIVE_SCHEMA_VERSION,
                archive_id: default_archive_id(mode),
                name: DEFAULT_ARCHIVE_NAME.to_owned(),
                selected_account: None,
                extra: Map::new(),
            };
            write_archive(archive_root, &archive)?;
            Ok(archive)
        }
    }
}

fn read_archive_unlocked(archive_root: &Path) -> Result<Option<ArchiveDocument>, ArchiveError> {
    let path = Document::Archive.path(archive_root);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(ArchiveError::Read { path, source }),
    };
    let schema: Schema = serde_json::from_slice(&bytes).map_err(|source| ArchiveError::Parse {
        path: path.clone(),
        source,
    })?;
    if schema.schema_version != ARCHIVE_SCHEMA_VERSION {
        return Err(ArchiveError::RefusedSchema {
            path,
            found: schema.schema_version,
            expected: ARCHIVE_SCHEMA_VERSION,
        });
    }
    let document: ArchiveDocument =
        serde_json::from_slice(&bytes).map_err(|source| ArchiveError::Parse {
            path: path.clone(),
            source,
        })?;
    if directory_id::decode(&document.archive_id).is_none() {
        return Err(ArchiveError::InvalidId { path });
    }
    if document
        .selected_account
        .as_deref()
        .is_some_and(|id| directory_id::decode(id).is_none())
    {
        return Err(ArchiveError::InvalidId { path });
    }
    Ok(Some(document))
}

fn write_archive(root: &Path, archive: &ArchiveDocument) -> Result<(), ArchiveError> {
    let path = Document::Archive.path(root);
    inspect_writable(&path, ARCHIVE_SCHEMA_VERSION)?;
    let bytes = serde_json::to_vec_pretty(archive).map_err(|source| ArchiveError::Write {
        path: path.clone(),
        source: io::Error::other(source),
    })?;
    write_atomic(&path, &bytes).map_err(|source| ArchiveError::Write { path, source })
}

pub(super) fn inspect_writable(path: &Path, expected: u32) -> Result<(), ArchiveError> {
    match document::inspect(path).map_err(|source| ArchiveError::Read {
        path: path.to_owned(),
        source,
    })? {
        Existing::Unreadable => Err(ArchiveError::RefusedUnreadable {
            path: path.to_owned(),
        }),
        Existing::Schema(found) if found != expected => Err(ArchiveError::RefusedSchema {
            path: path.to_owned(),
            found,
            expected,
        }),
        _ => Ok(()),
    }
}

fn executable_path() -> Result<PathBuf, ArchiveError> {
    let executable = axlauncher_storage::launcher_executable().map_err(ArchiveError::Executable)?;
    std::path::absolute(&executable).map_err(|source| ArchiveError::Read {
        path: executable,
        source,
    })
}

fn default_archive_id(mode: ArchiveMode) -> String {
    match mode {
        ArchiveMode::Installed => directory_id::encode(*Uuid::nil().as_bytes()),
        ArchiveMode::Portable => directory_id::encode(*Uuid::new_v4().as_bytes()),
    }
}

#[derive(Deserialize)]
pub(super) struct Schema {
    pub(super) schema_version: u32,
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/state/src/archives.rs"]
mod tests;
