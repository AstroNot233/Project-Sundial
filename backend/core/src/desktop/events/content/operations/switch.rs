// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_content_index::ContentIndex;
use axlauncher_instance_content::enabled_projects;
use axlauncher_storage::DataDir;

use super::super::{
    replacement::{Installed, StagedReplacement, stage_download},
    versions::fetch_versions,
};
use super::download_task::start_publish;
use crate::desktop::content::{
    ContentError, ProjectRef, SwitchOutcome, SwitchReport, VersionRef, adapters::on_remote,
};
use crate::desktop::downloads::{DownloadTaskKind, StageKind, TaskStages};

use super::super::ContentSelection;
use super::{
    ContentInstance, ContentOperation, ContentOperationKind, DesktopContent, OperationError,
    OperationOutcome, operation_error,
};

impl SwitchReport {
    fn failed(outcome: SwitchOutcome) -> Self {
        Self {
            relative_path: None,
            outcome,
            missing_required: Vec::new(),
        }
    }

    fn terminal(&self) -> OperationOutcome {
        let succeeded = usize::from(matches!(self.outcome, SwitchOutcome::Replaced(_)));
        OperationOutcome::Completed {
            succeeded,
            failed: 1 - succeeded,
        }
    }
}

impl DesktopContent {
    pub fn switch(
        &self,
        instance: &ContentInstance,
        selection: ContentSelection,
        version: VersionRef,
    ) -> Result<ContentOperation<SwitchReport>, OperationError> {
        self.operate_download(
            instance,
            ContentOperationKind::Switch,
            DownloadTaskKind::ContentSwitch,
            move |content, instance, stages| {
                content.run_switch(instance, selection, version, stages)
            },
        )
    }

    async fn run_switch(
        self,
        instance: ContentInstance,
        selection: ContentSelection,
        version: VersionRef,
        stages: TaskStages,
    ) -> Result<(SwitchReport, OperationOutcome), OperationError> {
        let cancel = stages.cancellation();
        let listed = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(OperationError::Cancelled),
            result = self.list(&instance) => result.map_err(operation_error)?,
        };
        let remote = stages.clone();
        let enabled = enabled_projects(&listed.entries);
        let data = self.data.clone();
        let remote_instance = instance.clone();
        let stage = on_remote(move || async move {
            tokio::select! {
                biased;
                () = cancel.cancelled() => Ok(None),
                result = stage_switch(data, remote_instance, selection, version, enabled, remote) => result.map(Some),
            }
        }).await.map_err(operation_error)?.ok_or(OperationError::Cancelled)?;
        let applied = match stage {
            Ok(staged) => {
                start_publish(&stages)?;
                self.apply_switch(instance, staged).await?
            }
            Err(outcome) => Err(outcome),
        };
        let report = match applied {
            Ok((replaced, missing_required)) => SwitchReport {
                relative_path: Some(replaced.relative_path),
                outcome: SwitchOutcome::Replaced(replaced.backup),
                missing_required,
            },
            Err(outcome) => SwitchReport::failed(outcome),
        };
        let terminal = report.terminal();
        Ok((report, terminal))
    }
    async fn apply_switch(
        self,
        instance: ContentInstance,
        staged: StagedReplacement,
    ) -> Result<
        Result<(axlauncher_state::profile::ReplacedContent, Vec<ProjectRef>), SwitchOutcome>,
        OperationError,
    > {
        tokio::task::spawn_blocking(move || staged.commit(&self.data, &self.tasks, &instance))
            .await
            .map_err(|_| OperationError::Runtime)
    }
}

async fn stage_switch(
    data: DataDir,
    instance: ContentInstance,
    selection: ContentSelection,
    version: VersionRef,
    enabled: BTreeSet<ProjectRef>,
    stages: TaskStages,
) -> Result<Result<StagedReplacement, SwitchOutcome>, ContentError> {
    instance.target()?;
    let cache = instance.read_cache()?;
    let index = ContentIndex::new(&data);
    let installed = match Installed::from_cache(index.session().as_ref(), &cache, selection) {
        Ok(installed) => installed,
        Err(outcome) => return Ok(Err(outcome)),
    };
    if !installed.uses_platform_of(&version) {
        return Ok(Err(SwitchOutcome::Changed));
    }
    let mut versions = fetch_versions(&data, std::slice::from_ref(&version)).await;
    let published = match versions.remove(&version) {
        Some(Ok(published)) => published,
        Some(Err(error)) => return Ok(Err(SwitchOutcome::Failed(error))),
        None => return Ok(Err(SwitchOutcome::Changed)),
    };
    let Some(origins) = published.origins() else {
        return Ok(Err(SwitchOutcome::ManualOnly));
    };
    let stage = stages.stage(StageKind::ContentFiles);
    stage.start();
    stage.set_expected(1, 0);
    let downloader = stage.pack_downloader(&data, origins);
    let _lease = downloader.hold();
    Ok(stage_download(
        &data,
        &instance,
        installed,
        published,
        &enabled,
        &downloader,
    )
    .await)
}
