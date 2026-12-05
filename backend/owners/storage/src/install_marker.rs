//! Installation metadata stored next to the installed application.

use std::fs;
use std::io;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::AtomicFile;

const NAME: &str = ".axolotl-install.json";
const SCHEMA_VERSION: u32 = 1;
const MAX_BYTES: u64 = 4096;

/// Metadata published by an installer after installing the executable.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallMarker {
    schema_version: u32,
    channel: String,
    installer_kind: String,
    installed_at: u64,
}

impl InstallMarker {
    /// The installation timestamp uses Unix seconds.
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

    /// Loads the marker for the current process executable.
    pub fn read_for_current_exe() -> io::Result<Option<Self>> {
        Self::read_for_exe(&launcher_executable()?)
    }

    pub(crate) fn read_for_exe(executable: &Path) -> io::Result<Option<Self>> {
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

    /// Writes to the executable directory on Windows/Linux or the bundle on macOS.
    pub fn write_to_install_dir(&self, directory: &Path) -> io::Result<()> {
        self.verify()?;
        let path = marker_path(directory);
        let mut pending = AtomicFile::new(&path)?;
        serde_json::to_writer(pending.file(), self)?;
        pending.commit(&path)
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
}

pub(super) fn launcher_executable() -> io::Result<PathBuf> {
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
        && value.len() <= 64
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
fn marker_for_executable(executable: &Path) -> Option<PathBuf> {
    application_bundle(executable).map(marker_path)
}

#[cfg(target_os = "macos")]
pub(super) fn application_bundle(executable: &Path) -> Option<&Path> {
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

fn marker_path(directory: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    let directory = directory.join("Contents/Resources");
    directory.join(NAME)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/storage/src/install_marker.rs"]
mod tests;
