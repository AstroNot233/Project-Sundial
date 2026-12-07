// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const STAGING_PREFIX: &str = ".axolotl-move-";

pub(super) struct MoveCheckpoint {
    from: PathBuf,
    to: PathBuf,
}

impl MoveCheckpoint {
    pub(super) fn new(from: &Path, to: &Path) -> Self {
        Self {
            from: from.to_owned(),
            to: to.to_owned(),
        }
    }

    pub(super) fn published(&self) -> io::Result<Option<super::RelocationOutcome>> {
        let source = self.from.try_exists()?;
        let destination = self.to.try_exists()?;
        if !source && destination && crate::is_real_directory(&fs::symlink_metadata(&self.to)?) {
            return Ok(Some(super::RelocationOutcome::Renamed));
        }
        Ok(None)
    }

    pub(super) fn staging_prefix(&self) -> &'static str {
        STAGING_PREFIX
    }

    pub(super) fn remove_stale_staging(&self) -> io::Result<()> {
        let parent = self.to.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let entries = fs::read_dir(parent)?.collect::<io::Result<Vec<_>>>()?;
        for entry in entries.iter().filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(STAGING_PREFIX)
        }) {
            remove_staging_entry(&entry.path())?;
        }
        Ok(())
    }

    pub(super) fn record_source(&self) -> io::Result<()> {
        fs::symlink_metadata(&self.from).map(|_| ())
    }

    pub(super) fn record_copy(&self, staging: &Path) -> io::Result<()> {
        if staging.parent() != self.to.parent() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Workspace staging must share the destination volume.",
            ));
        }
        Ok(())
    }
}

fn remove_staging_entry(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if crate::is_real_directory(&metadata) {
        return fs::remove_dir_all(path);
    }
    if metadata.file_type().is_symlink() {
        return fs::remove_file(path);
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "A workspace staging path is not a directory.",
    ))
}
