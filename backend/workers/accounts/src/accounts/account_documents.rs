// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Reader and schema shapes for the layered account documents.

use std::fs;
use std::io;
use std::path::Path;

use axlauncher_storage::{Document, directory_id};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::launcher_file::{LAUNCHERS_SCHEMA_VERSION, LaunchersFile};
use super::{AccountError, LauncherId, McAccount};

pub(super) const IDENTITY_SCHEMA_VERSION: u32 = 1;
pub(super) const PREFERENCES_SCHEMA_VERSION: u32 = 1;
pub(super) const ARCHIVE_SCHEMA_VERSION: u32 = 1;

pub(super) struct IdentityRecord {
    pub(super) launcher: LauncherId,
    pub(super) account: McAccount,
    pub(super) extra: Map<String, Value>,
}

pub(super) fn read_launchers(path: &Path) -> Result<LaunchersFile, AccountError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(LaunchersFile::default());
        }
        Err(error) => return Err(AccountError::Read(error)),
    };
    let schema: Schema = serde_json::from_slice(&bytes).map_err(|_| AccountError::Decode)?;
    if schema.schema_version != LAUNCHERS_SCHEMA_VERSION {
        return Err(AccountError::UnsupportedSchema(schema.schema_version));
    }
    serde_json::from_slice(&bytes).map_err(|_| AccountError::Decode)
}

pub(super) fn read_archive(root: &Path) -> Result<ArchiveSelection, AccountError> {
    let path = Document::Archive.path(root);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(ArchiveSelection::default());
        }
        Err(error) => return Err(AccountError::Read(error)),
    };
    let schema: Schema = serde_json::from_slice(&bytes).map_err(|_| AccountError::Decode)?;
    if schema.schema_version != ARCHIVE_SCHEMA_VERSION {
        return Err(AccountError::UnsupportedSchema(schema.schema_version));
    }
    serde_json::from_slice(&bytes).map_err(|_| AccountError::Decode)
}

pub(super) fn read_identities(root: &Path) -> Result<Vec<IdentityRecord>, AccountError> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(AccountError::Read(error)),
    };
    let mut identities = Vec::new();
    for entry in entries {
        let entry = entry.map_err(AccountError::Read)?;
        let Some((directory, identity)) = read_identity(entry)? else {
            continue;
        };
        if directory_id::decode(&identity.account.id.directory_id()) != Some(directory) {
            return Err(AccountError::InvalidHierarchy);
        }
        identities.push(IdentityRecord {
            launcher: identity.launcher,
            account: identity.account,
            extra: identity.extra,
        });
    }
    Ok(identities)
}

fn read_identity(entry: fs::DirEntry) -> Result<Option<([u8; 16], IdentityFile)>, AccountError> {
    if !entry.file_type().map_err(AccountError::Read)?.is_dir() {
        return Ok(None);
    }
    let Some(directory) = entry.file_name().to_str().and_then(directory_id::decode) else {
        return Ok(None);
    };
    let contents = match fs::read(Document::Identity.path(&entry.path())) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(AccountError::Read(error)),
    };
    let schema: Schema = serde_json::from_slice(&contents).map_err(|_| AccountError::Decode)?;
    if schema.schema_version != IDENTITY_SCHEMA_VERSION {
        return Err(AccountError::UnsupportedSchema(schema.schema_version));
    }
    serde_json::from_slice(&contents)
        .map(|identity| Some((directory, identity)))
        .map_err(|_| AccountError::Decode)
}

#[derive(Deserialize)]
pub(super) struct Schema {
    pub(super) schema_version: u32,
}

#[derive(Deserialize, Serialize)]
pub(super) struct IdentityFile {
    pub(super) schema_version: u32,
    pub(super) launcher: LauncherId,
    pub(super) account: McAccount,
    #[serde(flatten, default)]
    pub(super) extra: Map<String, Value>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct ArchiveSelection {
    pub(super) schema_version: u32,
    pub(super) archive_id: String,
    pub(super) name: String,
    #[serde(default)]
    pub(super) selected_account: Option<String>,
    #[serde(flatten, default)]
    pub(super) extra: Map<String, Value>,
}

impl Default for ArchiveSelection {
    fn default() -> Self {
        Self {
            schema_version: ARCHIVE_SCHEMA_VERSION,
            archive_id: directory_id::encode(*uuid::Uuid::nil().as_bytes()),
            name: "Default".to_owned(),
            selected_account: None,
            extra: Map::new(),
        }
    }
}
