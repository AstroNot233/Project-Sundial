// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Atomic settings updates and their change report.

use std::fs;
use std::io;
use std::path::Path;

use axlauncher_storage::{DataDir, Document};
use serde_json::{Map, Value};

use super::{
    RawSettings, SETTINGS_SCHEMA_VERSION, SettingsData, SettingsError, lock_settings,
    read_settings_data, write_document, write_settings,
};
use crate::document::Schema;

/// The settings document after an update and whether it changed on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsWrite {
    pub data: SettingsData,
    pub changed: bool,
}

/// Writes `data`, refusing to replace a document this build does not own.
pub fn save_settings(paths: &DataDir, data: &SettingsData) -> Result<(), SettingsError> {
    update_settings(paths, |current| current.clone_from(data)).map(|_| ())
}

/// A settings update sees the latest document while holding the writer lock.
pub fn update_settings(
    paths: &DataDir,
    update: impl FnOnce(&mut SettingsData),
) -> Result<SettingsWrite, SettingsError> {
    try_update_settings(paths, |data| {
        update(data);
        Ok(())
    })
}

/// Validates and updates the latest settings under the same writer lock.
pub fn try_update_settings(
    paths: &DataDir,
    update: impl FnOnce(&mut SettingsData) -> Result<(), SettingsError>,
) -> Result<SettingsWrite, SettingsError> {
    let _guard = lock_settings(paths)?;
    let path = paths.document(Document::Settings);
    let Some((mut data, mut document)) = editable_settings(&path)? else {
        let mut data = SettingsData::default();
        update(&mut data)?;
        write_settings(&path, &data)?;
        return Ok(SettingsWrite {
            data,
            changed: true,
        });
    };
    let before = data.clone();
    update(&mut data)?;
    let changed = data != before;
    if changed {
        apply_delta(
            &mut document.data,
            serialized_fields(&path, &before)?,
            serialized_fields(&path, &data)?,
        );
        write_document(&path, &document)?;
    }
    Ok(SettingsWrite { data, changed })
}

fn editable_settings(path: &Path) -> Result<Option<(SettingsData, RawSettings)>, SettingsError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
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
    let mut document: RawSettings = serde_json::from_slice(&bytes).map_err(|_| unreadable())?;
    let data = read_settings_data(&mut document.data).map_err(|_| unreadable())?;
    Ok(Some((data, document)))
}

fn serialized_fields(
    path: &Path,
    data: &SettingsData,
) -> Result<Map<String, Value>, SettingsError> {
    serde_json::to_value(data)
        .and_then(serde_json::from_value)
        .map_err(|source| SettingsError::Write {
            path: path.to_owned(),
            source: source.into(),
        })
}

fn apply_delta(
    raw: &mut Map<String, Value>,
    before: Map<String, Value>,
    after: Map<String, Value>,
) {
    for key in before.keys().filter(|key| !after.contains_key(*key)) {
        raw.remove(key);
    }
    for (key, value) in after {
        if before.get(&key) != Some(&value) {
            raw.insert(key, value);
        }
    }
}
