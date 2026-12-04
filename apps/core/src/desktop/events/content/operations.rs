// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use axlauncher_event::{EventEnvelope, EventOrigin, ReserveError};
use axlauncher_scheduler_backend::{Cancellation, Reply, SchedulerError};
use axlauncher_storage::DataDir;

use super::{
    ContentError, ContentFailure, ContentInstance, ContentTasks, DesktopContent, OperationError,
    OperationOutcome,
    command::{ContentCommand, ContentRequest, Report},
};

pub(super) mod download_task;
pub(super) mod remove;
pub(super) mod set_enabled;
pub(super) mod switch;
pub(super) mod upgrade;
pub use axlauncher_state::profile::{BackupOutcome, ContentRemoval, RemovedContent};
pub use remove::{RemovalItem, RemovalOutcome, RemovalReport};

/// The result and inventory revision produced by a content mutation.
#[derive(Debug, PartialEq, Eq)]
pub struct ContentOutput<R> {
    pub report: R,
    pub revision: u64,
}

/// The pending reply for an admitted content mutation.
#[must_use = "await the operation to receive its report"]
pub struct ContentOperation<R> {
    reply: Reply<ContentOutput<Report>, OperationError>,
    report: fn(Report) -> Option<R>,
}

impl<R> ContentOperation<R> {
    pub async fn result(self) -> Result<ContentOutput<R>, OperationError> {
        let ContentOutput { report, revision } = self.reply.await?;
        let report = (self.report)(report).ok_or(OperationError::Runtime)?;
        Ok(ContentOutput { report, revision })
    }
}

impl OperationError {
    pub(super) fn outcome(self) -> OperationOutcome {
        match self {
            Self::Closed | Self::Cancelled => OperationOutcome::Canceled,
            Self::InstanceChanged => OperationOutcome::Failed(ContentFailure::InstanceChanged),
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

impl DesktopContent {
    fn submit<R>(
        &self,
        instance: &ContentInstance,
        request: ContentRequest,
        report: fn(Report) -> Option<R>,
    ) -> Result<ContentOperation<R>, OperationError> {
        let reply = self.submit_request(instance, request, Cancellation::default())?;
        Ok(ContentOperation { reply, report })
    }

    pub(super) fn submit_request(
        &self,
        instance: &ContentInstance,
        request: ContentRequest,
        cancellation: Cancellation,
    ) -> Result<Reply<ContentOutput<Report>, OperationError>, OperationError> {
        let command = ContentCommand {
            data: self.data.clone(),
            instance: instance.clone(),
            request,
        };
        self.pipeline.try_submit_cancellable(
            EventEnvelope::new(
                self.tasks.scope(instance.game_directory()),
                EventOrigin::User,
                command,
            ),
            cancellation,
        )
    }
}
