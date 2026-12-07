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

use axlauncher_storage::{DataDir, Document, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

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

/// Reads the settings for the active data directory, creating the file with defaults when none
/// exists.
///
/// A document that does not parse is moved to `settings.json.invalid`, with
/// a numbered suffix if a backup already exists. Defaults are written in its
/// place. A document from another schema is read as defaults and left as it is
/// so that the build that wrote it can still read it.
pub fn load_settings(paths: &DataDir) -> Result<LoadedSettings, SettingsError> {
    let _guard = lock_settings(paths)?;
    let path = paths.document(Document::Settings);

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
        Err(_) => return quarantine(path, paths),
    };
    if schema.schema_version != SETTINGS_SCHEMA_VERSION {
        return Ok(LoadedSettings {
            data: SettingsData::default(),
            origin: SettingsOrigin::ReadOnlyOtherSchema {
                found: schema.schema_version,
            },
        });
    }
    let document = match serde_json::from_slice::<RawSettings>(&bytes)
        .and_then(|mut document| read_settings_data(&mut document.data))
    {
        Ok(document) => document,
        Err(_) => return quarantine(path, paths),
    };
    Ok(LoadedSettings {
        data: document,
        origin: SettingsOrigin::Stored,
    })
}

#[derive(Deserialize, Serialize)]
struct RawSettings {
    schema_version: u32,
    data: Map<String, Value>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

fn read_settings_data(raw: &mut Map<String, Value>) -> serde_json::Result<SettingsData> {
    migrate_download_connections(raw);
    serde_json::from_value(Value::Object(raw.clone()))
}

#[axlauncher_attributes::compat(
    reason = "Read retired max_concurrent_downloads key from early schema 1 settings.json",
    remove_when = "SETTINGS_SCHEMA_VERSION is bumped to 2"
)]
fn migrate_download_connections(raw: &mut Map<String, Value>) {
    if let Some(previous) = raw.remove("max_concurrent_downloads") {
        raw.entry("download_connections").or_insert(previous);
    }
}

fn quarantine(path: PathBuf, paths: &DataDir) -> Result<LoadedSettings, SettingsError> {
    let invalid = (0..)
        .map(|index| paths.settings_quarantine(index))
        .find(|candidate| !candidate.exists())
        .ok_or_else(|| SettingsError::Quarantine {
            path: path.clone(),
            source: io::Error::new(io::ErrorKind::AlreadyExists, "no free quarantine path"),
        })?;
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

fn lock_settings(paths: &DataDir) -> Result<fs::File, SettingsError> {
    paths.lock_document(Document::Settings).map_err(|error| {
        let (path, source) = error.into_parts();
        SettingsError::Write { path, source }
    })
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/state/src/settings.rs"]
mod tests;
