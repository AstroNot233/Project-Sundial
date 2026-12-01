// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::{ContentTasks, FolderRelease, State};
use crate::desktop::content::{FOLDER_RELEASE_TIMEOUT, OperationError};

impl ContentTasks {
    pub(in crate::desktop::events::content) fn admit_operation(
        self: &Arc<Self>,
        directory: &Path,
    ) -> Result<OperationHold, OperationError> {
        let mut state = self.state.lock().expect("content tasks");
        if state.closed {
            return Err(OperationError::Closed);
        }
        if state.running.contains_key(directory) {
            return Err(OperationError::Running);
        }
        if state.full()
            || state.moving.contains_key(directory)
            || state.operations.contains(directory)
        {
            return Err(OperationError::Busy);
        }
        state.operations.insert(directory.to_owned());
        Ok(OperationHold {
            state: Arc::clone(&self.state),
            directory: directory.to_owned(),
        })
    }

    pub(in crate::desktop::events::content) fn hold_mutation(
        self: &Arc<Self>,
        directory: &Path,
    ) -> Result<MutationHold, OperationError> {
        let mut state = self.state.lock().expect("content tasks");
        if state.closed {
            return Err(OperationError::Closed);
        }
        if state.running.contains_key(directory) {
            return Err(OperationError::Running);
        }
        assert!(state.mutating.insert(directory.to_owned()));
        Ok(MutationHold {
            state: Arc::clone(&self.state),
            directory: directory.to_owned(),
        })
    }
}

pub(in crate::desktop::events::content) struct OperationHold {
    state: Arc<Mutex<State>>,
    directory: PathBuf,
}

impl ContentTasks {
    pub(in crate::desktop::events::content) fn release_operation(
        self: &Arc<Self>,
        directory: &Path,
    ) -> io::Result<FolderRelease> {
        self.release_folder(directory, FOLDER_RELEASE_TIMEOUT, true)
    }
}

impl Drop for OperationHold {
    fn drop(&mut self) {
        self.state
            .lock()
            .expect("content tasks")
            .operations
            .remove(&self.directory);
    }
}

pub(in crate::desktop::events::content) struct MutationHold {
    state: Arc<Mutex<State>>,
    directory: PathBuf,
}

impl Drop for MutationHold {
    fn drop(&mut self) {
        self.state
            .lock()
            .expect("content tasks")
            .mutating
            .remove(&self.directory);
    }
}
