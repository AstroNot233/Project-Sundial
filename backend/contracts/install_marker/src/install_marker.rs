// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The marker document, its path rule and the rules that make it valid.

use std::fs;
use std::io;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File name read by the launcher beside the executable or in its macOS bundle.
pub const FILE_NAME: &str = ".axolotl-install.json";
/// Schema version produced and accepted by both sides.
pub const SCHEMA_VERSION: u32 = 1;
/// Largest marker the launcher reads, and the cap every writer enforces.
pub const MAX_BYTES: u64 = 4096;
/// Longest `channel` or `installer_kind` token.
const MAX_TOKEN_BYTES: usize = 64;

/// Installation metadata published after the launcher executable is in place.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallMarker {
    schema_version: u32,
    channel: String,
    installer_kind: String,
    installed_at: u64,
}

impl InstallMarker {
    /// Builds a schema-1 marker stamped with Unix seconds.
    pub fn new(channel: String, installer_kind: String, installed_at: u64) -> io::Result<Self> {
        let marker = Self {
            schema_version: SCHEMA_VERSION,
            channel,
            installer_kind,
            installed_at,
        };
        marker.verify()?;
        Ok(marker)
    }

    /// Loads the marker that belongs to the current process executable.
    pub fn read_for_current_exe() -> io::Result<Option<Self>> {
        Self::read_for_exe(&launcher_executable()?)
    }

    /// Loads the marker the launcher would read for `executable`.
    ///
    /// A missing file is `Ok(None)`. An unreadable, oversized, non-file or
    /// malformed marker is `InvalidData`. The read is capped at [`MAX_BYTES`]
    /// plus one byte so an oversized file is detected without being loaded.
    pub fn read_for_exe(executable: &Path) -> io::Result<Option<Self>> {
        let Some(path) = marker_for_executable(executable) else {
            return Ok(None);
        };
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if !metadata.is_file() || metadata.len() > MAX_BYTES {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(invalid());
        }
        let marker: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        marker.verify()?;
        Ok(Some(marker))
    }

    /// Validates the schema version, metadata tokens and timestamp.
    pub fn verify(&self) -> io::Result<()> {
        if self.schema_version == SCHEMA_VERSION
            && valid_token(&self.channel)
            && valid_token(&self.installer_kind)
            && self.installed_at > 0
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }

    /// The canonical wire bytes: compact JSON in declaration-field order.
    pub fn to_bytes(&self) -> io::Result<Vec<u8>> {
        self.verify()?;
        let bytes = serde_json::to_vec(self).map_err(|_| invalid())?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(invalid());
        }
        Ok(bytes)
    }
}

/// The directory whose marker the launcher reads for `executable`.
///
/// On macOS the executable must live at `Contents/MacOS/<name>` inside a
/// `.app` bundle, and the bundle root is the install directory. Everywhere
/// else the executable's parent directory is.
pub fn install_directory(executable: &Path) -> io::Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        application_bundle(executable)
            .map(Path::to_path_buf)
            .ok_or_else(missing_bundle)
    }
    #[cfg(not(target_os = "macos"))]
    {
        executable
            .parent()
            .filter(|directory| !directory.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .ok_or_else(missing_install_directory)
    }
}

/// The marker file inside an install directory.
///
/// On Windows and Linux `directory` is the executable's directory. On macOS it
/// is the `.app` bundle root, and the marker lives under `Contents/Resources`.
pub fn marker_path(directory: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    let directory = directory.join("Contents/Resources");
    directory.join(FILE_NAME)
}

/// The launcher executable whose marker decides the installed startup path.
pub fn launcher_executable() -> io::Result<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(path) = std::env::var_os("AXLAUNCHER_EXECUTABLE").map(PathBuf::from)
        && path.is_absolute()
    {
        return Ok(path);
    }
    std::env::current_exe()
}

fn valid_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_TOKEN_BYTES
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid Axolotl installation marker.",
    )
}

#[cfg(target_os = "macos")]
fn missing_bundle() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "A macOS launcher executable must live in Contents/MacOS inside a .app bundle.",
    )
}

#[cfg(not(target_os = "macos"))]
fn missing_install_directory() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "The launcher executable has no install directory.",
    )
}

#[cfg(target_os = "macos")]
fn marker_for_executable(executable: &Path) -> Option<PathBuf> {
    application_bundle(executable).map(marker_path)
}

#[cfg(target_os = "macos")]
pub fn application_bundle(executable: &Path) -> Option<&Path> {
    let directory = executable.parent()?;
    let contents = directory.parent()?;
    let bundle = contents.parent()?;
    (directory.ends_with("MacOS")
        && contents.ends_with("Contents")
        && bundle.extension().is_some_and(|ext| ext == "app"))
    .then_some(bundle)
}

#[cfg(not(target_os = "macos"))]
fn marker_for_executable(executable: &Path) -> Option<PathBuf> {
    executable.parent().map(marker_path)
}

#[cfg(test)]
#[path = "../../../../tests/backend/contracts/install_marker/src/install_marker.rs"]
mod tests;
