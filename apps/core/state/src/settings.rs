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

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_domain::memory::MemoryAllocation;
use axlauncher_storage::{Document, ManagedFile, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::document::{self, Existing, Schema};

/// The only settings schema this build writes.
pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

/// Which palette the user prefers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
}

/// Where a download source prefers to fetch from.
///
/// `Auto` keeps unverified installation inputs on official sources.
/// `OfficialOnly` disables mirrors, and `MirrorPreferred` trusts a configured
/// mirror for the selected category.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourcePreference {
    #[default]
    Auto,
    OfficialOnly,
    MirrorPreferred,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "SettingsDataDocument", into = "SettingsDataDocument")]
pub struct SettingsData {
    memory: MemoryAllocation,
    pub theme: ThemeChoice,
    /// The language of the launcher interface.
    launcher_language: LauncherLanguage,
    unrecognized_launcher_language: Option<Value>,
    /// The initial Minecraft language, with an empty value following the launcher.
    pub default_game_language: String,
    /// How many files may be requested at once.
    pub max_concurrent_downloads: u32,
    /// How many files may be written at once.
    pub max_concurrent_writes: u32,
    /// The page the launcher opens on.
    pub default_page: String,
    /// Whether the launcher may send usage data.
    pub telemetry: bool,
    /// Where the game's metadata comes from.
    pub minecraft_metadata_source: SourcePreference,
    /// Where the game's files come from.
    pub minecraft_file_source: SourcePreference,
    /// Where artifacts and metadata from Maven Central come from.
    pub maven_central_source: SourcePreference,
    /// Whether to forward Microsoft-account Minecraft services through Fallen-Proxy.
    pub use_fallen_proxy: bool,
    /// Fields a newer build wrote; saving keeps them for that build.
    pub extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Serialize, Deserialize)]
struct SettingsDataDocument {
    #[serde(default, deserialize_with = "document::read_preference")]
    memory: MemoryAllocation,
    #[serde(default)]
    theme: ThemeChoice,
    #[serde(default = "default_launcher_language_value")]
    launcher_language: Value,
    #[serde(default)]
    default_game_language: String,
    #[serde(default = "default_download_concurrency")]
    max_concurrent_downloads: u32,
    #[serde(default = "default_concurrency")]
    max_concurrent_writes: u32,
    #[serde(default)]
    default_page: String,
    #[serde(default)]
    telemetry: bool,
    #[serde(default)]
    minecraft_metadata_source: SourcePreference,
    #[serde(default)]
    minecraft_file_source: SourcePreference,
    #[serde(default)]
    maven_central_source: SourcePreference,
    #[serde(default)]
    use_fallen_proxy: bool,
    #[serde(flatten, default)]
    extra: BTreeMap<String, Value>,
}

/// A language supported by the launcher interface.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LauncherLanguage {
    #[default]
    #[serde(rename = "en-US")]
    English,
    #[serde(rename = "zh-CN")]
    SimplifiedChinese,
}

impl SettingsData {
    pub const fn memory(&self) -> MemoryAllocation {
        self.memory
    }

    pub fn set_memory(&mut self, memory: MemoryAllocation) {
        self.memory = memory;
    }

    pub const fn launcher_language(&self) -> LauncherLanguage {
        self.launcher_language
    }

    pub fn set_launcher_language(&mut self, language: LauncherLanguage) {
        self.launcher_language = language;
        self.unrecognized_launcher_language = None;
    }
}

impl From<SettingsDataDocument> for SettingsData {
    fn from(document: SettingsDataDocument) -> Self {
        let (launcher_language, unrecognized_launcher_language) =
            match serde_json::from_value(document.launcher_language.clone()) {
                Ok(language) => (language, None),
                Err(_) => (
                    LauncherLanguage::default(),
                    Some(document.launcher_language),
                ),
            };
        Self {
            memory: document.memory,
            theme: document.theme,
            launcher_language,
            unrecognized_launcher_language,
            default_game_language: document.default_game_language,
            max_concurrent_downloads: document.max_concurrent_downloads,
            max_concurrent_writes: document.max_concurrent_writes,
            default_page: document.default_page,
            telemetry: document.telemetry,
            minecraft_metadata_source: document.minecraft_metadata_source,
            minecraft_file_source: document.minecraft_file_source,
            maven_central_source: document.maven_central_source,
            use_fallen_proxy: document.use_fallen_proxy,
            extra: document.extra,
        }
    }
}

impl From<SettingsData> for SettingsDataDocument {
    fn from(data: SettingsData) -> Self {
        let launcher_language = data.unrecognized_launcher_language.unwrap_or_else(|| {
            serde_json::to_value(data.launcher_language).expect("language serializes")
        });
        Self {
            memory: data.memory,
            theme: data.theme,
            launcher_language,
            default_game_language: data.default_game_language,
            max_concurrent_downloads: data.max_concurrent_downloads,
            max_concurrent_writes: data.max_concurrent_writes,
            default_page: data.default_page,
            telemetry: data.telemetry,
            minecraft_metadata_source: data.minecraft_metadata_source,
            minecraft_file_source: data.minecraft_file_source,
            maven_central_source: data.maven_central_source,
            use_fallen_proxy: data.use_fallen_proxy,
            extra: data.extra,
        }
    }
}

fn default_launcher_language_value() -> Value {
    serde_json::to_value(LauncherLanguage::default()).expect("language serializes")
}

const fn default_download_concurrency() -> u32 {
    256
}

/// The file-writing width a fresh install starts with.
fn default_concurrency() -> u32 {
    10
}

impl Default for SettingsData {
    fn default() -> Self {
        Self {
            memory: MemoryAllocation::default(),
            theme: ThemeChoice::default(),
            launcher_language: LauncherLanguage::default(),
            unrecognized_launcher_language: None,
            default_game_language: String::new(),
            max_concurrent_downloads: default_download_concurrency(),
            max_concurrent_writes: default_concurrency(),
            default_page: "home".into(),
            telemetry: false,
            minecraft_metadata_source: SourcePreference::default(),
            minecraft_file_source: SourcePreference::default(),
            maven_central_source: SourcePreference::default(),
            use_fallen_proxy: false,
            extra: BTreeMap::new(),
        }
    }
}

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

#[derive(Debug)]
pub enum SettingsError {
    Read { path: PathBuf, source: io::Error },
    Write { path: PathBuf, source: io::Error },
    Quarantine { path: PathBuf, source: io::Error },
    RefusedSchema { path: PathBuf, found: u32 },
    RefusedUnreadable { path: PathBuf },
    ChangedMemory,
    Cancelled,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => {
                write!(formatter, "cannot read {}: {source}", path.display())
            }
            Self::Write { path, source } => {
                write!(formatter, "cannot write {}: {source}", path.display())
            }
            Self::Quarantine { path, source } => {
                write!(formatter, "cannot move {} aside: {source}", path.display())
            }
            Self::RefusedSchema { path, found } => write!(
                formatter,
                "{} uses schema {found}; this build writes schema {SETTINGS_SCHEMA_VERSION}",
                path.display()
            ),
            Self::RefusedUnreadable { path } => {
                write!(
                    formatter,
                    "{} is unreadable; refusing to replace it",
                    path.display()
                )
            }
            Self::ChangedMemory => write!(
                formatter,
                "The global memory setting changed. Reopen the editor to continue."
            ),
            Self::Cancelled => write!(formatter, "The settings edit was cancelled."),
        }
    }
}

impl std::error::Error for SettingsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. }
            | Self::Write { source, .. }
            | Self::Quarantine { source, .. } => Some(source),
            _ => None,
        }
    }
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

/// Writes `data`, refusing to replace a document this build does not own.
pub fn save_settings(root: &Path, data: &SettingsData) -> Result<(), SettingsError> {
    update_settings(root, |current| current.clone_from(data)).map(|_| ())
}

/// A settings update sees the latest document while holding the writer lock.
pub fn update_settings(
    root: &Path,
    update: impl FnOnce(&mut SettingsData),
) -> Result<SettingsData, SettingsError> {
    let _guard = lock_settings(root)?;
    let path = Document::Settings.path(root);
    let existing = document::inspect(&path).map_err(|source| SettingsError::Read {
        path: path.clone(),
        source,
    })?;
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
    update(&mut data);
    write_settings(&path, &data)?;
    Ok(data)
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
    if data.memory != expected {
        return Err(SettingsError::ChangedMemory);
    }
    data.set_memory(memory);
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
