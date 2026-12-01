// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Canonical paths of files the writer currently holds open.
///
/// The cleaner consults this set before every deletion. Paths are normalized
/// before comparison: local absolute paths are canonicalized, and Windows and
/// macOS names are folded so their case-insensitive filesystems cannot make an
/// active file look like a different entry.
#[derive(Debug, Default)]
pub struct ActiveFiles {
    paths: Mutex<HashSet<PathBuf>>,
}

impl ActiveFiles {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub(crate) fn insert(&self, path: &Path) {
        self.guard().insert(normalize(path));
    }

    pub(crate) fn remove(&self, path: &Path) {
        self.guard().remove(&normalize(path));
    }

    pub(crate) fn contains(&self, path: &Path) -> bool {
        self.guard().contains(&normalize(path))
    }

    /// Opens a file and registers it before another thread can delete it.
    pub(crate) fn open_and_track<T>(
        &self,
        path: &Path,
        open: impl FnOnce() -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        let mut paths = self.guard();
        let value = open()?;
        paths.insert(normalize(path));
        Ok(value)
    }

    /// Deletes a path only while it is absent from the active set.
    pub(crate) fn delete_unless_active(
        &self,
        path: &Path,
        delete: impl FnOnce() -> std::io::Result<()>,
    ) -> std::io::Result<bool> {
        let paths = self.guard();
        if paths.contains(&normalize(path)) {
            return Ok(false);
        }
        delete()?;
        Ok(true)
    }

    fn guard(&self) -> MutexGuard<'_, HashSet<PathBuf>> {
        self.paths
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn normalize(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let canonical = absolute.canonicalize().unwrap_or(absolute);
    fold_case(canonical)
}

#[cfg(any(windows, target_os = "macos"))]
fn fold_case(path: PathBuf) -> PathBuf {
    PathBuf::from(path.to_string_lossy().to_lowercase())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn fold_case(path: PathBuf) -> PathBuf {
    path
}
