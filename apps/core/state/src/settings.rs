// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The settings document.
//!
//! The file is an envelope: `{"schema_version": 1, "data": {...}}`. A version
//! this build does not write is read as defaults and left alone, never
//! converted.
//!
//! Raising the schema: a change that only adds an optional field with a
//! `serde(default)` does not need a bump, because an older build ignores the
//! unknown field and a newer build fills the default. Renaming, removing or
//! changing the meaning of a field does, because the two builds would disagree
//! about what the file means.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_domain::memory::MemoryAllocation;
use axlauncher_storage::{Document, ManagedFile, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::document::Schema;

mod update;

pub use super::settings_data::{
    DownloadSource, LauncherLanguage, SettingsChange, SettingsData, SourcePreference, ThemeChoice,
};

pub use update::{SettingsWrite, save_settings, try_update_settings, update_settings};

mod error;
pub use super::minecraft_root::MinecraftRoot;
pub use error::SettingsError;

/// The only settings schema this build writes.
pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SettingsDocument {
    schema_version: u32,
    data: SettingsData,
}

/// Where the settings in use came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsOrigin {
    /// There was no file; defaults were written so the next run has one.
    Created,
    /// The file was readable and current.
    Stored,
    /// The file could not be parsed; it was moved aside and defaults applied.
    Quarantined { path: PathBuf },
    /// The file belongs to another schema and was left untouched.
    ReadOnlyOtherSchema { found: u32 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedSettings {
    pub data: SettingsData,
    pub origin: SettingsOrigin,
}

/// Reads the settings under `root`, creating the file with defaults when none
/// exists.
///
/// A document that does not parse is moved to `settings.json.invalid`, so the
/// damaged bytes stay inspectable, and defaults are written in its place. A
/// document from another schema is read as defaults and left as it is: it
/// belongs to another build, and rewriting it would destroy that build's data.
pub fn load_settings(root: &Path) -> Result<LoadedSettings, SettingsError> {
    let _guard = lock_settings(root)?;
    let path = Document::Settings.path(root);

    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let data = SettingsData::default();
            write_settings(&path, &data)?;
            return Ok(LoadedSettings {
                data,
                origin: SettingsOrigin::Created,
            });
        }
        Err(source) => return Err(SettingsError::Read { path, source }),
    };

    let schema = match serde_json::from_slice::<Schema>(&bytes) {
        Ok(schema) => schema,
        Err(_) => return quarantine(path, ManagedFile::SettingsQuarantine.path(root)),
    };
    if schema.schema_version != SETTINGS_SCHEMA_VERSION {
        return Ok(LoadedSettings {
            data: SettingsData::default(),
            origin: SettingsOrigin::ReadOnlyOtherSchema {
                found: schema.schema_version,
            },
        });
    }
    let document = match serde_json::from_slice::<SettingsDocument>(&bytes) {
        Ok(document) => document,
        Err(_) => return quarantine(path, ManagedFile::SettingsQuarantine.path(root)),
    };
    Ok(LoadedSettings {
        data: document.data,
        origin: SettingsOrigin::Stored,
    })
}

fn quarantine(path: PathBuf, invalid: PathBuf) -> Result<LoadedSettings, SettingsError> {
    fs::rename(&path, &invalid).map_err(|source| SettingsError::Quarantine {
        path: path.clone(),
        source,
    })?;

    let data = SettingsData::default();
    write_settings(&path, &data)?;
    Ok(LoadedSettings {
        data,
        origin: SettingsOrigin::Quarantined { path: invalid },
    })
}

/// A memory edit preserves the latest unrelated settings and envelope fields.
pub fn set_memory_if_current(
    root: &Path,
    expected: MemoryAllocation,
    memory: MemoryAllocation,
    begin_commit: impl FnOnce() -> bool,
) -> Result<SettingsData, SettingsError> {
    let _guard = lock_settings(root)?;
    let path = Document::Settings.path(root);
    let (mut data, mut document) = editable_settings(&path)?;
    if !data.replace_memory_if_current(expected, memory) {
        return Err(SettingsError::ChangedMemory);
    }
    document["data"]["memory"] = serde_json::to_value(memory).expect("memory serializes");
    if !begin_commit() {
        return Err(SettingsError::Cancelled);
    }
    write_document(&path, &document)?;
    Ok(data)
}

fn editable_settings(path: &Path) -> Result<(SettingsData, Value), SettingsError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let data = SettingsData::default();
            let document = SettingsDocument {
                schema_version: SETTINGS_SCHEMA_VERSION,
                data: data.clone(),
            };
            return Ok((
                data,
                serde_json::to_value(document).expect("settings serialize"),
            ));
        }
        Err(source) => {
            return Err(SettingsError::Read {
                path: path.to_owned(),
                source,
            });
        }
    };
    let unreadable = || SettingsError::RefusedUnreadable {
        path: path.to_owned(),
    };
    let schema: Schema = serde_json::from_slice(&bytes).map_err(|_| unreadable())?;
    if schema.schema_version != SETTINGS_SCHEMA_VERSION {
        return Err(SettingsError::RefusedSchema {
            path: path.to_owned(),
            found: schema.schema_version,
        });
    }
    let parsed: SettingsDocument = serde_json::from_slice(&bytes).map_err(|_| unreadable())?;
    let document: Value = serde_json::from_slice(&bytes).map_err(|_| unreadable())?;
    if !document.get("data").is_some_and(Value::is_object) {
        return Err(unreadable());
    }
    Ok((parsed.data, document))
}

fn write_settings(path: &Path, data: &SettingsData) -> Result<(), SettingsError> {
    let document = SettingsDocument {
        schema_version: SETTINGS_SCHEMA_VERSION,
        data: data.clone(),
    };
    write_document(path, &document)
}

fn write_document(path: &Path, document: &impl Serialize) -> Result<(), SettingsError> {
    let bytes = serde_json::to_vec_pretty(document).expect("settings document serializes");
    write_atomic(path, &bytes).map_err(|source| SettingsError::Write {
        path: path.to_path_buf(),
        source,
    })
}

fn lock_settings(root: &Path) -> Result<fs::File, SettingsError> {
    Document::Settings.lock(root).map_err(|error| {
        let (path, source) = error.into_parts();
        SettingsError::Write { path, source }
    })
}

#[cfg(test)]
#[path = "../../../../tests/apps/core/state/src/settings.rs"]
mod tests;
