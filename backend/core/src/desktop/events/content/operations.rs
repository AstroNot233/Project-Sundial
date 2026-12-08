// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use axlauncher_event::ReserveError;
use axlauncher_scheduler_backend::{Pipeline, SchedulerError};
use axlauncher_storage::DataDir;

use super::{ContentError, ContentFailure, ContentTasks, OperationError, OperationOutcome};

mod client;
mod command;
mod download_task;
mod finalize;
mod install;
mod installed_projects;
mod plan;
mod remove;
mod set_enabled;
mod switch;
mod upgrade;

pub(super) type ContentPipeline = Pipeline<command::ContentCommand, finalize::ContentFinalizer>;
pub use axlauncher_state::profile::{BackupOutcome, ContentRemoval, RemovedContent};
pub use client::ContentClient;
pub use command::{ContentOperation, ContentOutput};
pub use install::ContentInstallReport;
pub use installed_projects::InstalledProjects;
pub use plan::{ContentPlan, PlanNote, PlanNoteKind, Suggestion, Unresolved, UnresolvedReason};
pub use remove::{RemovalItem, RemovalOutcome, RemovalReport};

impl OperationError {
    pub(super) fn outcome(self) -> OperationOutcome {
        match self {
            Self::Closed | Self::Cancelled => OperationOutcome::Canceled,
            Self::InstanceChanged => OperationOutcome::Failed(ContentFailure::InstanceChanged),
            Self::Stale => OperationOutcome::Failed(ContentFailure::Stale),
            _ => OperationOutcome::Failed(ContentFailure::InventoryUnavailable),
        }
    }
}

impl From<SchedulerError> for OperationError {
    fn from(error: SchedulerError) -> Self {
        match error {
            SchedulerError::Busy => Self::Busy,
            SchedulerError::Cancelled => Self::Cancelled,
            SchedulerError::Closed => Self::Closed,
            _ => Self::Runtime,
        }
    }
}

impl From<ReserveError> for OperationError {
    fn from(error: ReserveError) -> Self {
        match error {
            ReserveError::Closed => Self::Closed,
            ReserveError::TimedOut => Self::Busy,
        }
    }
}

impl From<ContentError> for OperationError {
    fn from(error: ContentError) -> Self {
        match error {
            ContentError::InstanceChanged => Self::InstanceChanged,
            _ => Self::Runtime,
        }
    }
}

pub(super) struct ContentWriter {
    pub(super) data: DataDir,
    pub(super) tasks: Arc<ContentTasks>,
}
