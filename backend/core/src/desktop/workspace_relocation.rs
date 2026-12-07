// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Startup relocation orchestration across Storage and State.

use std::io;
use std::path::Path;
use std::sync::{Arc, atomic::AtomicBool};

use axlauncher_event::EventOrigin;
use axlauncher_scheduler_backend::{Reply, SchedulerError};
use axlauncher_state::locations::{
    LocationsError, PendingWorkspace, WorkspaceAction, WorkspaceStage, load_locations,
    update_locations,
};
use axlauncher_storage::{DataDir, DataPath, Directory, Document};

use super::events::DesktopEvents;

#[path = "workspace_relocation/events.rs"]
mod events;
use events::{ProgressReporter, terminal};
pub use events::{
    WorkspaceRelocationPhase, WorkspaceRelocationProgress, WorkspaceRelocationSettled,
    WorkspaceRelocationTerminal,
};

#[derive(Clone)]
pub struct WorkspaceRelocationClient {
    data: DataDir,
    pending: PendingWorkspace,
    events: DesktopEvents,
}

pub enum WorkspaceRelocationResult {
    Completed {
        data: DataDir,
        notice: Option<String>,
    },
    Cancelled {
        data: DataDir,
    },
}

impl WorkspaceRelocationClient {
    pub(super) fn new(data: DataDir, pending: PendingWorkspace, events: DesktopEvents) -> Self {
        Self {
            data,
            pending,
            events,
        }
    }

    pub fn destination(&self) -> &Path {
        self.pending.to()
    }

    pub fn is_cleanup(&self) -> bool {
        self.pending.stage() == WorkspaceStage::Cleanup
    }

    pub fn start(
        &self,
        cancel: Arc<AtomicBool>,
    ) -> Reply<WorkspaceRelocationResult, WorkspaceRelocationError> {
        self.submit(false, cancel)
    }

    pub fn keep_current(&self) -> Reply<WorkspaceRelocationResult, WorkspaceRelocationError> {
        self.submit(true, Arc::default())
    }

    fn submit(
        &self,
        keep_current: bool,
        cancel: Arc<AtomicBool>,
    ) -> Reply<WorkspaceRelocationResult, WorkspaceRelocationError> {
        let reservation = match self
            .events
            .try_reserve(axlauncher_event::EventScope::System)
        {
            Ok(reservation) => reservation,
            Err(error) => return Reply::ready(Err(WorkspaceRelocationError::Event(error))),
        };
        let (send, receive) = futures::channel::oneshot::channel();
        let client = self.clone();
        self.events.spawn_cleanup(async move {
            let result = tokio::task::spawn_blocking(move || client.perform(keep_current, &cancel))
                .await
                .unwrap_or(Err(SchedulerError::Interrupted.into()));
            publish_terminal(reservation, &result).await;
            drop(send.send(result));
        });
        Reply::waiting(receive)
    }

    fn perform(
        &self,
        keep_current: bool,
        cancel: &AtomicBool,
    ) -> Result<WorkspaceRelocationResult, WorkspaceRelocationError> {
        if keep_current {
            self.abandon()
        } else {
            self.execute(cancel)
        }
    }

    pub fn finish_startup(
        &self,
        lifecycle: &mut super::events::DesktopLifecycle,
        data: DataDir,
        notice: Option<String>,
    ) -> super::bootstrap::StartupSnapshot {
        super::bootstrap::finish_relocation(lifecycle, data, notice)
    }

    fn execute(
        &self,
        cancel: &AtomicBool,
    ) -> Result<WorkspaceRelocationResult, WorkspaceRelocationError> {
        let locations = load_locations(&self.data)?;
        let Some(pending) = locations.pending_workspace() else {
            return Ok(WorkspaceRelocationResult::Completed {
                data: self.data.clone(),
                notice: None,
            });
        };
        if pending.stage() == WorkspaceStage::Requested {
            return self.execute_requested(pending, cancel);
        }
        self.finish_copy(pending)
    }

    fn execute_requested(
        &self,
        pending: &PendingWorkspace,
        cancel: &AtomicBool,
    ) -> Result<WorkspaceRelocationResult, WorkspaceRelocationError> {
        let result = update_locations(&self.data, |locations| {
            self.publish_move(pending, cancel, locations)
        })?;
        match result.locations.pending_workspace() {
            Some(pending) => self.finish_copy(pending),
            None => Ok(WorkspaceRelocationResult::Cancelled {
                data: self.data.clone(),
            }),
        }
    }

    fn publish_move(
        &self,
        pending: &PendingWorkspace,
        cancel: &AtomicBool,
        locations: &mut axlauncher_state::locations::Locations,
    ) -> Result<(), LocationsError> {
        if locations.pending_workspace() != Some(pending)
            || pending.action() != WorkspaceAction::Move
        {
            return Err(self.invalid_pending());
        }
        validate_pending_destination(&self.data, pending, locations)?;
        validate_move_paths(&self.data, pending, locations)?;
        if !cancel.load(std::sync::atomic::Ordering::Acquire) {
            probe_game_lock(&self.data, pending.from())?;
        }
        let mut report = ProgressReporter::new(&self.events);
        match axlauncher_storage::relocate_tree(
            pending.from(),
            pending.to(),
            |sample| report.report(sample),
            cancel,
        ) {
            Ok(_) => {
                locations.mark_workspace_published();
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                locations.cancel_workspace_change()
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    fn finish_copy(
        &self,
        pending: &PendingWorkspace,
    ) -> Result<WorkspaceRelocationResult, WorkspaceRelocationError> {
        let mut paths = self.data.clone();
        paths.prepare_workspace(Some(pending.to()))?;
        let result = update_locations(&paths, |locations| {
            self.cleanup_pending(&paths, pending, locations)
        })?;
        Ok(WorkspaceRelocationResult::Completed {
            data: paths,
            notice: result.output,
        })
    }

    fn cleanup_pending(
        &self,
        paths: &DataDir,
        pending: &PendingWorkspace,
        locations: &mut axlauncher_state::locations::Locations,
    ) -> Result<Option<String>, LocationsError> {
        if locations.pending_workspace().is_none() {
            return Ok(None);
        }
        if locations.pending_workspace() != Some(pending) {
            return Err(self.invalid_pending());
        }
        validate_move_paths(&self.data, pending, locations)?;
        if let Err(error) = cleanup(paths, pending) {
            return Ok(Some(format!(
                "The new workspace is active. Cleanup will retry on the next start: {error}"
            )));
        }
        locations.finish_workspace_cleanup();
        Ok(None)
    }

    fn abandon(&self) -> Result<WorkspaceRelocationResult, WorkspaceRelocationError> {
        update_locations(&self.data, |locations| self.clear_pending(locations))?;
        Ok(WorkspaceRelocationResult::Cancelled {
            data: self.data.clone(),
        })
    }

    fn clear_pending(
        &self,
        locations: &mut axlauncher_state::locations::Locations,
    ) -> Result<(), LocationsError> {
        let Some(pending) = locations.pending_workspace() else {
            return Ok(());
        };
        if pending.stage() != WorkspaceStage::Requested
            || !pending.from().is_dir()
            || axlauncher_storage::workspace_move_published(pending.from(), pending.to())?
        {
            return Err(self.invalid_pending());
        }
        locations.cancel_workspace_change();
        Ok(())
    }

    fn invalid_pending(&self) -> LocationsError {
        LocationsError::InvalidPending {
            path: self.data.document(Document::Locations),
        }
    }
}

async fn publish_terminal(
    reservation: axlauncher_event::Reservation,
    result: &Result<WorkspaceRelocationResult, WorkspaceRelocationError>,
) {
    let event = reservation.envelope(EventOrigin::System, terminal(result), None);
    let delivery = super::events::publish_reserved(reservation, event);
    if let Err(error) = delivery.wait().await {
        tracing::warn!(%error, "workspace relocation terminal was interrupted");
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceRelocationError {
    #[error(transparent)]
    Scheduler(#[from] SchedulerError),
    #[error(transparent)]
    Event(#[from] axlauncher_event::ReserveError),
    #[error(transparent)]
    Locations(#[from] LocationsError),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl WorkspaceRelocationError {
    pub fn is_busy(&self) -> bool {
        let source = match self {
            Self::Io(source) | Self::Locations(LocationsError::InvalidLocation(source)) => source,
            _ => return false,
        };
        matches!(
            source.kind(),
            io::ErrorKind::ResourceBusy | io::ErrorKind::WouldBlock
        )
    }
}

fn cleanup(data: &DataDir, pending: &PendingWorkspace) -> Result<(), LocationsError> {
    let (from, to) = (pending.from(), pending.to());
    if from.try_exists()? && !axlauncher_storage::workspace_move_published(from, to)? {
        return Err(io::Error::other("The workspace publication receipt is missing.").into());
    }
    probe_game_lock(data, from)?;
    rebase_java_paths(data, from, to)?;
    axlauncher_storage::remove_relocated_tree(from)?;
    axlauncher_storage::finish_relocation_receipt(from, to)?;
    Ok(())
}

fn probe_game_lock(data: &DataDir, from: &Path) -> Result<(), LocationsError> {
    if !from.is_dir() {
        return Ok(());
    }
    if !axlauncher_storage::is_real_directory(&std::fs::symlink_metadata(from)?) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "The current workspace is not a real directory.",
        )
        .into());
    }
    let mut source = data.clone();
    source.set_directory(Directory::Workspace, Some(from))?;
    let guard = source
        .game()
        .lock(axlauncher_storage::GameAccess::Install)
        .map_err(io::Error::from)?;
    drop(guard);
    Ok(())
}

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/desktop/workspace_relocation.rs"]
mod tests;

fn validate_move_paths(
    data: &DataDir,
    pending: &PendingWorkspace,
    locations: &axlauncher_state::locations::Locations,
) -> Result<(), LocationsError> {
    let mut source = data.clone();
    source.set_directory(Directory::Workspace, Some(pending.from()))?;
    let registered = locations
        .minecraft_roots()
        .map(axlauncher_state::MinecraftRoot::path);
    axlauncher_minecraft_instances::validate_workspace(
        &source,
        pending.from() != data.default_workspace(),
        registered.chain([pending.to()]),
    )?;
    Ok(())
}

fn rebase_java_paths(
    data: &DataDir,
    from: &Path,
    to: &Path,
) -> Result<(), axlauncher_state::javas::JavasError> {
    axlauncher_state::javas::update(data, |catalog| {
        catalog.relocate_paths(|path, _| axlauncher_storage::rebase(path, from, to));
    })
}

pub(super) fn apply_switch(
    data: &DataDir,
    pending: &PendingWorkspace,
) -> Result<(), LocationsError> {
    if !matches!(
        axlauncher_storage::workspace_destination(pending.to())?,
        axlauncher_storage::WorkspaceDestination::Switch
    ) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "The selected workspace is unavailable.",
        )
        .into());
    }
    update_locations(data, |locations| {
        validate_pending_destination(data, pending, locations)?;
        if locations.pending_workspace() == Some(pending) && locations.apply_workspace_switch() {
            Ok(())
        } else {
            Err(LocationsError::InvalidPending {
                path: data.document(Document::Locations),
            })
        }
    })?;
    Ok(())
}

fn validate_pending_destination(
    data: &DataDir,
    pending: &PendingWorkspace,
    locations: &axlauncher_state::locations::Locations,
) -> Result<(), LocationsError> {
    let mut target = data.clone();
    target.set_directory(Directory::Workspace, Some(pending.to()))?;
    axlauncher_minecraft_instances::validate_workspace(
        &target,
        target.path(DataPath::Workspace) != data.default_workspace(),
        locations
            .minecraft_roots()
            .map(axlauncher_state::MinecraftRoot::path),
    )?;
    Ok(())
}
