// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use axlauncher_event::ReserveError;
use tokio::sync::Notify;

use super::{ContentTasks, State, lock_state};
use crate::desktop::content::{ContentError, FOLDER_RELEASE_TIMEOUT, OperationError};

#[derive(Default)]
pub(super) struct RefreshSettlement {
    idle: Condvar,
    changed: Notify,
}

impl RefreshSettlement {
    pub(super) fn notify(&self) {
        self.idle.notify_all();
        self.changed.notify_waiters();
    }
}

#[derive(Default)]
pub(super) struct DirectoryAccess {
    launches: usize,
    relocations: usize,
    inspections: usize,
    operation: Option<OperationPhase>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OperationPhase {
    Preparing,
    Writing,
}

#[derive(Clone, Copy)]
enum Holder {
    Launch,
    Relocation,
    Inspection,
    Operation,
    Write,
}

impl DirectoryAccess {
    pub(super) fn allows_refresh(&self) -> bool {
        self.relocations == 0 && !self.has_operation()
    }

    pub(super) fn has_operation(&self) -> bool {
        self.operation.is_some()
    }

    fn allows_launch(&self) -> bool {
        self.relocations == 0 && self.operation != Some(OperationPhase::Writing)
    }

    fn running(&self) -> bool {
        self.launches != 0
    }

    fn idle(&self) -> bool {
        self.allows_refresh() && !self.running() && !self.inspecting()
    }

    fn inspecting(&self) -> bool {
        self.inspections != 0
    }

    fn acquire(&mut self, holder: Holder) {
        match holder {
            Holder::Launch => self.launches += 1,
            Holder::Relocation => self.relocations += 1,
            Holder::Inspection => self.inspections += 1,
            Holder::Operation => self.operation = Some(OperationPhase::Preparing),
            Holder::Write => self.operation = Some(OperationPhase::Writing),
        }
    }

    fn release(&mut self, holder: Holder) {
        match holder {
            Holder::Launch => self.launches -= 1,
            Holder::Relocation => self.relocations -= 1,
            Holder::Inspection => self.inspections -= 1,
            Holder::Operation => self.operation = None,
            Holder::Write => self.operation = self.operation.map(|_| OperationPhase::Preparing),
        }
    }
}

pub(in crate::desktop) struct DirectoryHold {
    state: Arc<Mutex<State>>,
    directory: PathBuf,
    holder: Holder,
}

impl Drop for DirectoryHold {
    fn drop(&mut self) {
        let mut state = self.state.lock().expect("content tasks");
        let access = state
            .directories
            .get_mut(&self.directory)
            .expect("active directory hold");
        access.release(self.holder);
        if access.idle() {
            state.directories.remove(&self.directory);
        }
    }
}

impl ContentTasks {
    pub(in crate::desktop::events::content) fn hold_inspection(
        &self,
        directory: &Path,
    ) -> Result<DirectoryHold, ContentError> {
        let mut state = lock_state(&self.state);
        if state.closed || !state.allows_refresh(directory) {
            return Err(io::Error::from(io::ErrorKind::ResourceBusy).into());
        }
        state.interrupt_maintenance();
        Ok(self.hold(&mut state, directory, Holder::Inspection))
    }

    pub(in crate::desktop) fn hold_running(
        &self,
        directory: &Path,
    ) -> Result<DirectoryHold, ReserveError> {
        let mut state = lock_state(&self.state);
        if !state
            .directories
            .get(directory)
            .is_none_or(DirectoryAccess::allows_launch)
        {
            return Err(ReserveError::TimedOut);
        }
        state.interrupt_maintenance();
        Ok(self.hold(&mut state, directory, Holder::Launch))
    }

    pub(in crate::desktop) fn release(
        &self,
        directory: &Path,
        timeout: Duration,
    ) -> io::Result<DirectoryHold> {
        let mut state = lock_state(&self.state);
        if state
            .directories
            .get(directory)
            .is_some_and(|access| access.has_operation() || access.inspecting())
        {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        state.interrupt_maintenance();
        let hold = self.hold(&mut state, directory, Holder::Relocation);
        self.wait_for_refreshes(state, directory, timeout)?;
        Ok(hold)
    }

    pub(in crate::desktop::events::content) fn admit_operation(
        &self,
        directory: &Path,
    ) -> Result<DirectoryHold, OperationError> {
        let mut state = lock_state(&self.state);
        if state.closed {
            return Err(OperationError::Closed);
        }
        if state
            .directories
            .get(directory)
            .is_some_and(DirectoryAccess::running)
        {
            return Err(OperationError::Running);
        }
        if state.full()
            || !state.allows_refresh(directory)
            || state
                .directories
                .get(directory)
                .is_some_and(DirectoryAccess::inspecting)
        {
            return Err(OperationError::Busy);
        }
        state.interrupt_maintenance();
        Ok(self.hold(&mut state, directory, Holder::Operation))
    }

    pub(in crate::desktop::events::content) fn quiesce_for_operation(
        &self,
        directory: &Path,
    ) -> Result<(), OperationError> {
        let state = lock_state(&self.state);
        self.wait_for_refreshes(state, directory, FOLDER_RELEASE_TIMEOUT)
            .map_err(|_| OperationError::Busy)
    }

    pub(in crate::desktop::events::content) async fn quiesce(
        &self,
        directory: &Path,
    ) -> Result<(), OperationError> {
        lock_state(&self.state).cancel_refreshes(directory);
        tokio::time::timeout(FOLDER_RELEASE_TIMEOUT, self.wait_until_settled(directory))
            .await
            .map_err(|_| OperationError::Busy)
    }

    async fn wait_until_settled(&self, directory: &Path) {
        let mut settled = self.settled.changed.notified();
        while lock_state(&self.state).refreshing(directory) {
            settled.await;
            settled = self.settled.changed.notified();
        }
    }

    pub(in crate::desktop::events::content) fn hold_mutation(
        &self,
        directory: &Path,
    ) -> Result<DirectoryHold, OperationError> {
        let mut state = lock_state(&self.state);
        if state.closed {
            return Err(OperationError::Closed);
        }
        let access = state
            .directories
            .get(directory)
            .ok_or(OperationError::Runtime)?;
        if access.running() {
            return Err(OperationError::Running);
        }
        if access.operation != Some(OperationPhase::Preparing) {
            return Err(OperationError::Busy);
        }
        Ok(self.hold(&mut state, directory, Holder::Write))
    }

    fn hold(&self, state: &mut State, directory: &Path, holder: Holder) -> DirectoryHold {
        state
            .directories
            .entry(directory.to_owned())
            .or_default()
            .acquire(holder);
        DirectoryHold {
            state: Arc::clone(&self.state),
            directory: directory.to_owned(),
            holder,
        }
    }

    fn wait_for_refreshes(
        &self,
        state: MutexGuard<'_, State>,
        directory: &Path,
        timeout: Duration,
    ) -> io::Result<()> {
        state.cancel_refreshes(directory);
        let (state, _) = self
            .settled
            .idle
            .wait_timeout_while(state, timeout, |state| state.refreshing(directory))
            .expect("wait for content tasks");
        if state.refreshing(directory) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "instance content refresh is still active",
            ));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::desktop) fn is_running(&self, directory: &Path) -> bool {
        self.state
            .lock()
            .unwrap()
            .directories
            .get(directory)
            .is_some_and(DirectoryAccess::running)
    }
}

#[cfg(test)]
#[path = "../../../../../../../tests/backend/core/src/desktop/events/content/tasks/access.rs"]
mod tests;
