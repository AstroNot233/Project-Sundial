// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, io};

use axlauncher_domain::memory::MaximumHeap;
use axlauncher_storage::{AtomicFile, ManagedFile, is_real_directory};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const SCHEMA_VERSION: u32 = 1;

pub enum SettingChange {
    Isolation(bool),
    Heap {
        expected: Option<MaximumHeap>,
        value: Option<MaximumHeap>,
    },
}

/// Axolotl-owned preferences kept beside a native Minecraft version.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    schema_version: u32,
    isolated: bool,
    memory: Option<MaximumHeap>,
    playtime: Playtime,
    source: Option<Source>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            isolated: true,
            memory: None,
            playtime: Playtime::default(),
            source: None,
            extra: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn isolated(&self) -> bool {
        self.isolated
    }

    pub fn memory(&self) -> Option<MaximumHeap> {
        self.memory
    }

    pub fn playtime(&self) -> &Playtime {
        &self.playtime
    }

    pub fn source(&self) -> Option<&Source> {
        self.source.as_ref()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Playtime {
    pub total_seconds: u64,
    pub session_count: u64,
    /// Decimal Unix timestamp in seconds.
    pub last_played_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Source {
    pub provider: String,
    pub project_id: Option<String>,
    pub version_id: String,
    pub file_name: Option<String>,
}

pub(super) fn read(directory: &Path) -> io::Result<Settings> {
    let path = ManagedFile::MinecraftInstanceSettings.path(directory);
    let Some(bytes) = read_sidecar(&path)? else {
        return Ok(Settings::default());
    };
    let error = |reason: &dyn std::fmt::Display| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {reason}", path.display()),
        )
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|cause| error(&cause))?;
    if let Some(schema) = value.get("schema_version")
        && schema.as_u64() != Some(u64::from(SCHEMA_VERSION))
    {
        return Err(error(&format_args!("Unsupported sidecar schema {schema}")));
    }
    serde_json::from_value(value).map_err(|cause| error(&cause))
}

fn read_sidecar(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    match parent.symlink_metadata() {
        Ok(metadata) if is_real_directory(&metadata) => (),
        Ok(_) => return Err(io::ErrorKind::NotADirectory.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
        Ok(metadata) if metadata.is_file() => fs::read(path).map(Some),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is not a regular sidecar file.", path.display()),
        )),
    }
}

pub(super) fn change(directory: &Path, change: SettingChange) -> io::Result<()> {
    let mut settings = read(directory)?;
    match change {
        SettingChange::Isolation(value) => settings.isolated = value,
        SettingChange::Heap { expected, value } => {
            if settings.memory != expected {
                return Err(io::Error::other(
                    "The instance heap changed. Reopen the editor to continue.",
                ));
            }
            settings.memory = value;
        }
    }
    write(directory, &settings)
}

pub(super) fn record_playtime(directory: &Path, duration: Duration) -> io::Result<()> {
    let mut settings = read(directory)?;
    let playtime = &mut settings.playtime;
    playtime.total_seconds = playtime.total_seconds.saturating_add(duration.as_secs());
    playtime.session_count = playtime.session_count.saturating_add(1);
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    playtime.last_played_at = Some(elapsed.as_secs().to_string());
    write(directory, &settings)
}

fn write(directory: &Path, settings: &Settings) -> io::Result<()> {
    let path = ManagedFile::MinecraftInstanceSettings.path(directory);
    let mut staging = AtomicFile::new(&path)?;
    staging
        .file()
        .write_all(&serde_json::to_vec_pretty(settings)?)?;
    staging.commit(&path)
}

pub(super) fn set_source(directory: &Path, source: Source) -> io::Result<()> {
    let mut settings = read(directory)?;
    settings.source = Some(source);
    write(directory, &settings)
}
