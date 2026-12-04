// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use axlauncher_scheduler_backend::Cancellation;
use tokio_util::sync::CancellationToken;

use crate::desktop::downloads::{
    DownloadCenter, DownloadTaskKind, StageKind, TaskOutcome, TaskOwner, TaskStages,
};

use super::super::{ContentInstance, ContentTasks, OperationError, OperationOutcome};

pub(in super::super) struct PendingDownload {
    owner: Option<TaskOwner>,
    command: Cancellation,
    shutdown: CancellationToken,
}

impl PendingDownload {
    pub(in super::super) fn begin(
        downloads: &DownloadCenter,
        kind: DownloadTaskKind,
        instance: &ContentInstance,
        command: Cancellation,
        tasks: &Arc<ContentTasks>,
    ) -> Result<Self, OperationError> {
        let label = instance
            .directory()
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .unwrap_or("Minecraft");
        let owner = downloads
            .begin(kind, label, &[StageKind::ContentFiles, StageKind::Publish])
            .map_err(|_| OperationError::Closed)?;
        Ok(Self {
            owner: Some(owner),
            command,
            shutdown: tasks.shutdown().clone(),
        })
    }

    pub(in super::super) fn stages(&self) -> Result<TaskStages, OperationError> {
        self.owner
            .as_ref()
            .map(TaskOwner::stages)
            .ok_or(OperationError::Runtime)
    }

    pub(in super::super) fn begin_commit(&self) -> Result<(), OperationError> {
        if self.shutdown.is_cancelled() {
            return Err(OperationError::Cancelled);
        }
        let stages = self.stages()?;
        if !stages.begin_commit() {
            return Err(OperationError::Cancelled);
        }
        stages.stage(StageKind::ContentFiles).done();
        stages.stage(StageKind::Publish).start();
        Ok(())
    }

    pub(in super::super) fn finish(mut self, result: Result<OperationOutcome, OperationError>) {
        if let Some(owner) = self.owner.take() {
            let outcome = match result {
                Ok(OperationOutcome::Completed { failed: 0, .. }) => TaskOutcome::Completed,
                Err(OperationError::Cancelled) => TaskOutcome::Cancelled,
                _ => TaskOutcome::Failed,
            };
            owner.finish(outcome);
        }
    }
}

impl Drop for PendingDownload {
    fn drop(&mut self) {
        if (self.command.is_cancelled() || self.shutdown.is_cancelled())
            && let Some(owner) = self.owner.take()
        {
            owner.finish(TaskOutcome::Cancelled);
        }
    }
}
