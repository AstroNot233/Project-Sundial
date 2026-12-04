// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_content_index::ContentIndex;
use axlauncher_storage::DataDir;

use super::super::{
    replacement::{Installed, StagedReplacement, stage_download},
    versions::fetch_versions,
};
use crate::desktop::content::{ContentError, ProjectRef, SwitchOutcome, SwitchReport, VersionRef};
use crate::desktop::downloads::{StageKind, TaskStages};

use super::super::{
    ContentSelection,
    command::{ContentRequest, Report},
};
use super::{
    ContentInstance, ContentOperation, ContentWriter, DesktopContent, OperationError,
    OperationOutcome,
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
        self.submit(
            instance,
            ContentRequest::Switch(selection, version),
            |report| match report {
                Report::Switch(report) => Some(report),
                _ => None,
            },
        )
    }
}

impl ContentWriter {
    pub(in super::super) fn commit_switch(
        &self,
        instance: &ContentInstance,
        staged: Result<StagedReplacement, SwitchOutcome>,
    ) -> (SwitchReport, OperationOutcome) {
        let applied = staged.and_then(|staged| staged.commit(&self.data, &self.tasks, instance));
        let report = match applied {
            Ok((replaced, missing_required)) => SwitchReport {
                relative_path: Some(replaced.relative_path),
                outcome: SwitchOutcome::Replaced(replaced.backup),
                missing_required,
            },
            Err(outcome) => SwitchReport::failed(outcome),
        };
        let terminal = report.terminal();
        (report, terminal)
    }
}

pub(in super::super) async fn stage_switch(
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
