// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Download tasks for mutations that stage replacements before committing them.

use crate::desktop::downloads::{DownloadTaskKind, StageKind, TaskOutcome, TaskStages};

use super::{
    ContentInstance, ContentOperation, ContentOperationKind, DesktopContent, OperationError,
    OperationOutcome,
};

impl DesktopContent {
    pub(super) fn operate_download<R, F>(
        &self,
        instance: &ContentInstance,
        kind: ContentOperationKind,
        download: DownloadTaskKind,
        work: impl FnOnce(Self, ContentInstance, TaskStages) -> F + Send + 'static,
    ) -> Result<ContentOperation<R>, OperationError>
    where
        R: Send + 'static,
        F: Future<Output = Result<(R, OperationOutcome), OperationError>> + Send + 'static,
    {
        self.operate(instance, kind, move |content, instance| {
            let label = instance
                .directory()
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .unwrap_or("Minecraft");
            let owner = content.downloads.begin(
                download,
                label,
                &[StageKind::ContentFiles, StageKind::Publish],
            );
            Self::finish_download(owner, content, instance, work)
        })
    }

    async fn finish_download<
        R,
        F: Future<Output = Result<(R, OperationOutcome), OperationError>>,
    >(
        owner: Result<
            crate::desktop::downloads::TaskOwner,
            crate::desktop::downloads::DownloadsClosed,
        >,
        content: DesktopContent,
        instance: ContentInstance,
        work: impl FnOnce(DesktopContent, ContentInstance, TaskStages) -> F,
    ) -> Result<(R, OperationOutcome), OperationError> {
        let owner = owner.map_err(|_| OperationError::Closed)?;
        let result = work(content, instance, owner.stages()).await;
        owner.finish(match result {
            Ok((_, OperationOutcome::Completed { failed: 0, .. })) => TaskOutcome::Completed,
            Err(OperationError::Cancelled) => TaskOutcome::Cancelled,
            _ => TaskOutcome::Failed,
        });
        result
    }
}

pub(super) fn start_publish(stages: &TaskStages) -> Result<(), OperationError> {
    if !stages.begin_commit() {
        return Err(OperationError::Cancelled);
    }
    stages.stage(StageKind::ContentFiles).done();
    stages.stage(StageKind::Publish).start();
    Ok(())
}
