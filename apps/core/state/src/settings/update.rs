// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Atomic settings updates and their change report.

use std::fs;
use std::path::Path;

use axlauncher_storage::Document;

use super::{
    SETTINGS_SCHEMA_VERSION, SettingsData, SettingsDocument, SettingsError, lock_settings,
    write_settings,
};
use crate::document::{self, Existing};

/// The settings document after an update and whether it changed on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsWrite {
    pub data: SettingsData,
    pub changed: bool,
}

/// Writes `data`, refusing to replace a document this build does not own.
pub fn save_settings(root: &Path, data: &SettingsData) -> Result<(), SettingsError> {
    update_settings(root, |current| current.clone_from(data)).map(|_| ())
}

/// A settings update sees the latest document while holding the writer lock.
pub fn update_settings(
    root: &Path,
    update: impl FnOnce(&mut SettingsData),
) -> Result<SettingsWrite, SettingsError> {
    try_update_settings(root, |data| {
        update(data);
        Ok(())
    })
}

/// Validates and updates the latest settings under the same writer lock.
pub fn try_update_settings(
    root: &Path,
    update: impl FnOnce(&mut SettingsData) -> Result<(), SettingsError>,
) -> Result<SettingsWrite, SettingsError> {
    let _guard = lock_settings(root)?;
    let path = Document::Settings.path(root);
    let existing = document::inspect(&path).map_err(|source| SettingsError::Read {
        path: path.clone(),
        source,
    })?;
    let mut changed = matches!(&existing, Existing::Missing);
    let mut data = match existing {
        Existing::Missing => SettingsData::default(),
        Existing::Schema(SETTINGS_SCHEMA_VERSION) => {
            let bytes = fs::read(&path).map_err(|source| SettingsError::Read {
                path: path.clone(),
                source,
            })?;
            serde_json::from_slice::<SettingsDocument>(&bytes)
                .map_err(|_| SettingsError::RefusedUnreadable { path: path.clone() })?
                .data
        }
        Existing::Schema(found) => {
            return Err(SettingsError::RefusedSchema { path, found });
        }
        Existing::Unreadable => return Err(SettingsError::RefusedUnreadable { path }),
    };
    let before = data.clone();
    update(&mut data)?;
    changed |= data != before;
    if changed {
        write_settings(&path, &data)?;
    }
    Ok(SettingsWrite { data, changed })
}
