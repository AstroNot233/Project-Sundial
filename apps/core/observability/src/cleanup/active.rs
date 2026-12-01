// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;
use std::io;
use std::sync::{Mutex, MutexGuard};

use cap_std::fs::File;

use crate::log_fs::FileIdentity;

/// Identities of files the writer currently holds open.
#[derive(Debug, Default)]
pub struct ActiveFiles {
    files: Mutex<HashMap<FileIdentity, usize>>,
}

impl ActiveFiles {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn remove(&self, identity: FileIdentity) {
        let mut files = self.guard();
        let std::collections::hash_map::Entry::Occupied(mut entry) = files.entry(identity) else {
            return;
        };
        *entry.get_mut() -= 1;
        if *entry.get() == 0 {
            entry.remove();
        }
    }

    /// Opens a file and registers it before another thread can delete it.
    pub(crate) fn open_and_track(
        &self,
        open: impl FnOnce() -> io::Result<(File, FileIdentity)>,
    ) -> io::Result<(File, FileIdentity)> {
        let mut files = self.guard();
        let (file, identity) = open()?;
        *files.entry(identity).or_default() += 1;
        Ok((file, identity))
    }

    /// Runs deletion under the same lock as opening and registering a file.
    pub(crate) fn delete_unless_active<T>(
        &self,
        identity: FileIdentity,
        delete: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<Option<T>> {
        let files = self.guard();
        if files.contains_key(&identity) {
            return Ok(None);
        }
        delete().map(Some)
    }

    fn guard(&self) -> MutexGuard<'_, HashMap<FileIdentity, usize>> {
        self.files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
