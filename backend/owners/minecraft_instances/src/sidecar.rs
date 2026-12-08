// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, io};

use axlauncher_domain::memory::MaximumHeap;
use axlauncher_domain::pack::{PackLink, PackLock};
use axlauncher_storage::{AtomicFile, GameAccess, GameDir, ManagedFile, is_real_directory};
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
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    schema_version: u32,
    isolated: bool,
    memory: Option<MaximumHeap>,
    playtime: Playtime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pack: Option<Box<PackLink>>,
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
            pack: None,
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

    pub fn pack(&self) -> Option<&PackLink> {
        self.pack.as_deref()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Playtime {
    pub total_seconds: u64,
    pub session_count: u64,
    /// Decimal Unix timestamp in seconds.
    pub last_played_at: Option<String>,
}

/// Why the launcher could not read or update native instance settings.
#[derive(Debug)]
pub enum SidecarError {
    UnsupportedSchema { found: Option<u64> },
    Invalid { path: PathBuf, reason: String },
    Io(io::Error),
    Linked,
    PackLockCleanup(io::Error),
}

impl fmt::Display for SidecarError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchema { found: Some(found) } => {
                write!(formatter, "Unsupported sidecar schema {found}")
            }
            Self::UnsupportedSchema { found: None } => {
                formatter.write_str("Missing or invalid sidecar schema version")
            }
            Self::Invalid { path, reason } => write!(formatter, "{}: {reason}", path.display()),
            Self::Io(error) => error.fmt(formatter),
            Self::PackLockCleanup(error) => write!(
                formatter,
                "The modpack was unlinked, but its lock could not be removed: {error}"
            ),
            Self::Linked => {
                formatter.write_str("Unlink the modpack before turning off instance isolation.")
            }
        }
    }
}

impl std::error::Error for SidecarError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) | Self::PackLockCleanup(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for SidecarError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<SidecarError> for io::Error {
    fn from(error: SidecarError) -> Self {
        match error {
            SidecarError::Io(source) => source,
            SidecarError::Linked | SidecarError::PackLockCleanup(_) => Self::other(error),
            _ => Self::new(io::ErrorKind::InvalidData, error),
        }
    }
}

pub(super) fn read(directory: &Path) -> Result<Settings, SidecarError> {
    let path = ManagedFile::MinecraftInstanceSettings.path(directory);
    let Some(bytes) = read_sidecar(&path)? else {
        return Ok(Settings::default());
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|cause| invalid(&path, cause))?;
    let found = value.get("schema_version").and_then(Value::as_u64);
    if found != Some(u64::from(SCHEMA_VERSION)) {
        return Err(SidecarError::UnsupportedSchema { found });
    }
    let settings: Settings =
        serde_json::from_value(value).map_err(|cause| invalid(&path, cause))?;
    if let Some(pack) = settings.pack() {
        pack.validate().map_err(|reason| invalid(&path, reason))?;
        if !settings.isolated() {
            return Err(invalid(&path, "a linked instance must be isolated"));
        }
    }
    Ok(settings)
}

fn invalid(path: &Path, reason: impl fmt::Display) -> SidecarError {
    SidecarError::Invalid {
        path: path.to_owned(),
        reason: reason.to_string(),
    }
}

fn read_sidecar(path: &Path) -> Result<Option<Vec<u8>>, SidecarError> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid(path, "the sidecar path must have a parent"))?;
    match parent.symlink_metadata() {
        Ok(metadata) if is_real_directory(&metadata) => (),
        Ok(_) => {
            return Err(invalid(
                path,
                "the sidecar directory must be a real directory",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(metadata) if metadata.is_file() => Ok(Some(fs::read(path)?)),
        Ok(_) => Err(invalid(path, "the sidecar must be a regular file")),
    }
}

pub(super) fn change(
    game: &GameDir,
    directory: &Path,
    change: SettingChange,
) -> Result<(), SidecarError> {
    let _writer = lock_settings(game, directory)?;
    let mut settings = read(directory)?;
    match change {
        SettingChange::Isolation(false) if settings.pack.is_some() => {
            return Err(SidecarError::Linked);
        }
        SettingChange::Isolation(value) => settings.isolated = value,
        SettingChange::Heap { expected, value } => {
            if settings.memory != expected {
                return Err(io::Error::other(
                    "The instance heap changed. Reopen the editor to continue.",
                )
                .into());
            }
            settings.memory = value;
        }
    }
    write(directory, &settings)
}

pub(super) fn record_playtime(
    game: &GameDir,
    directory: &Path,
    duration: Duration,
) -> Result<(), SidecarError> {
    let _writer = lock_settings(game, directory)?;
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

fn lock_settings(game: &GameDir, directory: &Path) -> io::Result<fs::File> {
    game.lock(GameAccess::WriteInstanceSettings(directory))
        .map_err(io::Error::other)
}

fn write(directory: &Path, settings: &Settings) -> Result<(), SidecarError> {
    let path = ManagedFile::MinecraftInstanceSettings.path(directory);
    write_document(&path, settings)
}

pub(super) fn set_staged_pack(
    directory: &Path,
    link: &PackLink,
    lock: &PackLock,
) -> Result<(), SidecarError> {
    let path = ManagedFile::MinecraftPackLock.path(directory);
    link.validate().map_err(|reason| invalid(&path, reason))?;
    lock.validate().map_err(|reason| invalid(&path, reason))?;
    let sidecar = ManagedFile::MinecraftInstanceSettings.path(directory);
    if read_sidecar(&sidecar)?.is_some() {
        return Err(invalid(&sidecar, "the private stage already has a sidecar"));
    }
    let settings = Settings {
        pack: Some(Box::new(link.clone())),
        ..Settings::default()
    };
    write_document(&path, lock)?;
    write(directory, &settings)
}

pub(super) fn read_pack_lock(directory: &Path) -> Result<Option<PackLock>, SidecarError> {
    if read(directory)?.pack().is_none() {
        return Ok(None);
    }
    let path = ManagedFile::MinecraftPackLock.path(directory);
    let bytes = read_sidecar(&path)?.ok_or_else(|| invalid(&path, "the pack lock is missing"))?;
    let lock: PackLock = serde_json::from_slice(&bytes).map_err(|cause| invalid(&path, cause))?;
    lock.validate().map_err(|reason| invalid(&path, reason))?;
    Ok(Some(lock))
}

pub(super) fn upgrade_staged_pack(
    directory: &Path,
    link: &PackLink,
    lock: &PackLock,
) -> Result<(), SidecarError> {
    let path = ManagedFile::MinecraftPackLock.path(directory);
    link.validate().map_err(|reason| invalid(&path, reason))?;
    lock.validate().map_err(|reason| invalid(&path, reason))?;
    let mut settings = read(directory)?;
    if !settings.isolated() || settings.pack().is_none() {
        return Err(invalid(
            &path,
            "a pack upgrade needs an isolated, linked instance",
        ));
    }
    settings.pack = Some(Box::new(link.clone()));
    write_document(&path, lock)?;
    write(directory, &settings)
}

pub(super) fn unlink_pack(game: &GameDir, directory: &Path) -> Result<bool, SidecarError> {
    let _writer = lock_settings(game, directory)?;
    let mut settings = read(directory)?;
    if settings.pack.take().is_none() {
        return Ok(false);
    }
    write(directory, &settings)?;
    match fs::remove_file(ManagedFile::MinecraftPackLock.path(directory)) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(SidecarError::PackLockCleanup(error)),
    }
}

fn write_document(path: &Path, document: &impl Serialize) -> Result<(), SidecarError> {
    let bytes = serde_json::to_vec_pretty(document).map_err(|cause| invalid(path, cause))?;
    let mut staging = AtomicFile::new(path)?;
    staging.file().write_all(&bytes)?;
    Ok(staging.commit(path)?)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/minecraft_instances/src/sidecar.rs"]
mod tests;
