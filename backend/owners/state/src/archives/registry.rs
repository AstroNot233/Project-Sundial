// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! L1 archive registry entries and the move/copy reconciliation state machine.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_storage::{Document, RunMode, directory_id, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::{
    ARCHIVES_SCHEMA_VERSION, ArchiveDocument, ArchiveError, ArchiveOutcome, Schema,
    inspect_writable,
};

/// One registered archive root in L1 `.axolotl/archives.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveRegistration {
    pub archive_id: String,
    pub root_path: PathBuf,
    pub executable_path: PathBuf,
    pub mode: ArchiveMode,
}

/// How the registered archive is launched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveMode {
    Installed,
    Portable,
}

impl From<RunMode> for ArchiveMode {
    fn from(mode: RunMode) -> Self {
        match mode {
            RunMode::Installed => Self::Installed,
            RunMode::Portable => Self::Portable,
        }
    }
}

/// The L1 archive registry stored under `.axolotl/archives.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveRegistry {
    pub schema_version: u32,
    #[serde(default)]
    pub archives: Vec<ArchiveRegistration>,
    #[serde(flatten, default)]
    pub extra: Map<String, Value>,
}

impl Default for ArchiveRegistry {
    fn default() -> Self {
        Self {
            schema_version: ARCHIVES_SCHEMA_VERSION,
            archives: Vec::new(),
            extra: Map::new(),
        }
    }
}

pub(super) fn read_registry(path: &Path) -> Result<ArchiveRegistry, ArchiveError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(ArchiveRegistry::default());
        }
        Err(source) => {
            return Err(ArchiveError::Read {
                path: path.to_owned(),
                source,
            });
        }
    };
    let schema: Schema = serde_json::from_slice(&bytes).map_err(|source| ArchiveError::Parse {
        path: path.to_owned(),
        source,
    })?;
    if schema.schema_version != ARCHIVES_SCHEMA_VERSION {
        return Err(ArchiveError::RefusedSchema {
            path: path.to_owned(),
            found: schema.schema_version,
            expected: ARCHIVES_SCHEMA_VERSION,
        });
    }
    let registry: ArchiveRegistry =
        serde_json::from_slice(&bytes).map_err(|source| ArchiveError::Parse {
            path: path.to_owned(),
            source,
        })?;
    let mut seen = BTreeSet::new();
    for entry in &registry.archives {
        if directory_id::decode(&entry.archive_id).is_none() {
            return Err(ArchiveError::InvalidId {
                path: path.to_owned(),
            });
        }
        if !seen.insert(entry.archive_id.as_str()) {
            return Err(ArchiveError::DuplicateRegistration {
                path: path.to_owned(),
                archive_id: entry.archive_id.clone(),
            });
        }
    }
    Ok(registry)
}

pub(super) fn write_registry(path: &Path, registry: &ArchiveRegistry) -> Result<(), ArchiveError> {
    inspect_writable(path, ARCHIVES_SCHEMA_VERSION)?;
    let bytes = serde_json::to_vec_pretty(registry).map_err(|source| ArchiveError::Write {
        path: path.to_owned(),
        source: io::Error::other(source),
    })?;
    write_atomic(path, &bytes).map_err(|source| ArchiveError::Write {
        path: path.to_owned(),
        source,
    })
}

pub(super) fn reconcile(
    registry: &mut ArchiveRegistry,
    archive: &mut ArchiveDocument,
    current_root: &Path,
    executable: &Path,
    mode: ArchiveMode,
) -> Result<ArchiveOutcome, ArchiveError> {
    let Some(index) = registry
        .archives
        .iter()
        .position(|entry| entry.archive_id == archive.archive_id)
    else {
        registry.archives.push(registration(
            archive.archive_id.clone(),
            current_root,
            executable,
            mode,
        ));
        return Ok(ArchiveOutcome::Registered);
    };

    let previous = &registry.archives[index];
    if same_directory(&previous.root_path, current_root) {
        let changed = previous.executable_path != executable || previous.mode != mode;
        registry.archives[index].executable_path = executable.to_owned();
        registry.archives[index].mode = mode;
        return Ok(if changed {
            ArchiveOutcome::Moved
        } else {
            ArchiveOutcome::Unchanged
        });
    }

    let old_root = previous.root_path.clone();
    match old_archive_id(&old_root)? {
        OldArchive::Same(id) if id == archive.archive_id => {
            archive.archive_id = directory_id::encode(*Uuid::new_v4().as_bytes());
            registry.archives.push(registration(
                archive.archive_id.clone(),
                current_root,
                executable,
                mode,
            ));
            return Ok(ArchiveOutcome::Copied);
        }
        OldArchive::Unreadable => {
            return Err(ArchiveError::RefusedUnreadable {
                path: Document::Archive.path(&old_root),
            });
        }
        OldArchive::Missing | OldArchive::Same(_) => {}
    }

    registry.archives[index].root_path = current_root.to_owned();
    registry.archives[index].executable_path = executable.to_owned();
    registry.archives[index].mode = mode;
    Ok(ArchiveOutcome::Moved)
}

enum OldArchive {
    Missing,
    Unreadable,
    Same(String),
}

fn old_archive_id(root: &Path) -> Result<OldArchive, ArchiveError> {
    let path = Document::Archive.path(root);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(OldArchive::Missing),
        Err(source) => {
            return Err(ArchiveError::Read { path, source });
        }
    };
    let Ok(schema) = serde_json::from_slice::<Schema>(&bytes) else {
        return Ok(OldArchive::Unreadable);
    };
    if schema.schema_version != super::ARCHIVE_SCHEMA_VERSION {
        return Ok(OldArchive::Unreadable);
    }
    Ok(serde_json::from_slice::<ArchiveDocument>(&bytes)
        .map_or(OldArchive::Unreadable, |archive| {
            OldArchive::Same(archive.archive_id)
        }))
}

fn registration(
    archive_id: String,
    root_path: &Path,
    executable_path: &Path,
    mode: ArchiveMode,
) -> ArchiveRegistration {
    ArchiveRegistration {
        archive_id,
        root_path: root_path.to_owned(),
        executable_path: executable_path.to_owned(),
        mode,
    }
}

fn same_directory(left: &Path, right: &Path) -> bool {
    let canonical = |path: &Path| dunce::canonicalize(path).or_else(|_| std::path::absolute(path));
    match (canonical(left), canonical(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}
