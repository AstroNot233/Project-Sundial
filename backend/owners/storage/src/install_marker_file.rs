// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Publishes the install marker with storage's atomic writer.

use std::io::{self, Write as _};
use std::path::Path;

use axlauncher_install_marker::{InstallMarker, marker_path};

use crate::AtomicFile;

/// Publishes `marker` atomically for the launcher installed under `directory`.
///
/// The marker's bytes come from the shared contract; only the staging file and
/// rename belong here, because atomic publication is storage's resource.
pub fn write_install_marker(marker: &InstallMarker, directory: &Path) -> io::Result<()> {
    let path = marker_path(directory);
    let bytes = marker.to_bytes()?;
    let mut pending = AtomicFile::new(&path)?;
    pending.file().write_all(&bytes)?;
    pending.commit(&path)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/storage/src/install_marker_file.rs"]
mod tests;
