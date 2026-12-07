// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::RelocationOutcome;

pub(super) struct MoveCheckpoint<'a> {
    from: &'a Path,
    to: &'a Path,
    key: String,
}

impl<'a> MoveCheckpoint<'a> {
    pub(super) fn new(from: &'a Path, to: &'a Path) -> Self {
        let mut digest = Sha256::new();
        digest.update(from.as_os_str().as_encoded_bytes());
        digest.update([0]);
        digest.update(to.as_os_str().as_encoded_bytes());
        Self {
            from,
            to,
            key: hex::encode(digest.finalize()),
        }
    }

    pub(super) fn published(&self) -> io::Result<Option<RelocationOutcome>> {
        let metadata = match fs::symlink_metadata(self.to) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if !crate::is_real_directory(&metadata) {
            return Ok(None);
        }
        match fs::read(self.marker(self.to)) {
            Ok(bytes) if bytes == b"renamed" && !self.from.try_exists()? => {
                Ok(Some(RelocationOutcome::Renamed))
            }
            Ok(bytes) if bytes == b"copied" => Ok(Some(RelocationOutcome::Copied)),
            Ok(_) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The workspace move receipt is invalid.",
            )),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) fn staging_prefix(&self) -> String {
        format!(".axolotl-move-{}-", self.key)
    }

    pub(super) fn remove_stale_staging(&self) -> io::Result<()> {
        let parent = self.to.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let prefix = self.staging_prefix();
        let entries = fs::read_dir(parent)?.collect::<io::Result<Vec<_>>>()?;
        for entry in entries
            .iter()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        {
            remove_staging_entry(&entry.path())?;
        }
        Ok(())
    }

    pub(super) fn record_source(&self) -> io::Result<()> {
        self.record(self.from, b"renamed")
    }

    pub(super) fn record_copy(&self, staging: &Path) -> io::Result<()> {
        self.record(staging, b"copied")
    }

    fn record(&self, root: &Path, contents: &[u8]) -> io::Result<()> {
        let receipt = self.marker(root);
        let mut staged = crate::AtomicFile::new(&receipt)?;
        staged.file().write_all(contents)?;
        staged.commit_durable(&receipt)
    }

    pub(super) fn marker(&self, root: &Path) -> PathBuf {
        root.join(format!(".axolotl-move-{}.receipt", self.key))
    }
}

fn remove_staging_entry(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if crate::is_real_directory(&metadata) {
        return fs::remove_dir_all(path);
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "A workspace staging path is not a real directory.",
    ))
}
