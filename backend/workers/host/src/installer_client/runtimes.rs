// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Host-owned runtime locks cover every relayed runtime write.

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axlauncher_storage::DirectoryDocument;
use tokio::task::JoinSet;

use crate::Request;
use crate::installation::Reply;

const LOCK_RETRY_DELAY: Duration = Duration::from_millis(100);

type ResultHold = (u64, PathBuf, io::Result<File>);

pub(super) struct RuntimeHolds {
    root: PathBuf,
    active: HashMap<PathBuf, Arc<[File]>>,
    pending: JoinSet<ResultHold>,
}

impl RuntimeHolds {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            root,
            active: HashMap::new(),
            pending: JoinSet::new(),
        }
    }

    pub(super) fn acquire(
        &mut self,
        request: &Request<Reply>,
        callback: u64,
        directory: PathBuf,
    ) -> Result<(), String> {
        if self.active.contains_key(&directory)
            || !self.pending.is_empty()
            || !one_child(&self.root, &directory)
        {
            return request.respond(callback, Err::<(), _>("Invalid Java runtime lock request."));
        }
        self.pending.spawn(async move {
            let result = lock_runtime(&directory).await;
            (callback, directory, result)
        });
        Ok(())
    }

    pub(super) fn release(&mut self, directory: &Path) -> Result<(), String> {
        self.active
            .remove(directory)
            .map(|_| ())
            .ok_or_else(|| "The Java runtime was not locked.".into())
    }

    pub(super) fn guard(
        &self,
        destination: &Path,
        game: &Arc<[File]>,
    ) -> Result<Arc<[File]>, String> {
        if !destination.starts_with(&self.root) {
            return Ok(game.clone());
        }
        if destination
            .components()
            .any(|part| part == Component::ParentDir)
        {
            return Err("Invalid Java runtime destination.".into());
        }
        self.active
            .iter()
            .find(|(path, _)| destination.starts_with(path))
            .map(|(_, lock)| Arc::clone(lock))
            .ok_or_else(|| "The Java runtime destination is not locked.".into())
    }

    pub(super) fn waiting(&self) -> bool {
        !self.pending.is_empty()
    }

    pub(super) async fn next(&mut self) -> Result<ResultHold, String> {
        self.pending
            .join_next()
            .await
            .ok_or("No pending Java runtime lock.")?
            .map_err(|error| error.to_string())
    }

    pub(super) fn respond(
        &mut self,
        request: &Request<Reply>,
        (callback, directory, result): ResultHold,
    ) -> Result<(), String> {
        let response = result
            .map(|file| {
                self.active.insert(directory, Arc::new([file]));
            })
            .map_err(|error| error.to_string());
        request.respond(callback, response)
    }
}

fn one_child(root: &Path, directory: &Path) -> bool {
    directory.strip_prefix(root).is_ok_and(|relative| {
        let mut parts = relative.components();
        matches!(parts.next(), Some(Component::Normal(name)) if name.to_str().is_some_and(axlauncher_domain::is_portable_directory_name))
            && parts.next().is_none()
    })
}

/// Waits asynchronously for exclusive ownership of managed runtime provisioning.
pub async fn lock_runtime(directory: &Path) -> io::Result<File> {
    loop {
        match DirectoryDocument::RuntimeReceipt
            .lock(directory)
            .map_err(io::Error::from)
        {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                tokio::time::sleep(LOCK_RETRY_DELAY).await
            }
            result => return result,
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/workers/host/src/installer_client/runtimes.rs"]
mod tests;
