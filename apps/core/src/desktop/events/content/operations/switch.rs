// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_content_index::{Cache, ContentIndex};
use axlauncher_instance_content::enabled_projects;
use axlauncher_storage::DataDir;

use crate::desktop::content::{
    ContentError, ProjectRef, SwitchOutcome, SwitchReport, VersionRef, adapters::on_remote, listing,
};
use crate::desktop::downloads::for_pack;

use super::super::versions::fetch_versions;

use super::{
    ContentInstance, ContentOperation, ContentOperationKind, ContentSelection, DesktopContent,
    OperationError, OperationOutcome, operation_error,
    replacement::{Installed, StagedReplacement, stage_download},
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
        self.operate(
            instance,
            ContentOperationKind::Switch,
            move |content, instance| content.run_switch(instance, selection, version),
        )
    }

    async fn run_switch(
        self,
        instance: ContentInstance,
        selection: ContentSelection,
        version: VersionRef,
    ) -> Result<(SwitchReport, OperationOutcome), OperationError> {
        let listed = self.list(&instance).await.map_err(operation_error)?;
        let enabled = enabled_projects(&listed.entries);
        let data = self.data.clone();
        let remote_instance = instance.clone();
        let stage =
            on_remote(move || stage_switch(data, remote_instance, selection, version, enabled))
                .await
                .map_err(operation_error)?;
        let applied = match stage {
            Ok(staged) => tokio::task::spawn_blocking(move || {
                staged.commit(&self.data, &self.tasks, &instance)
            })
            .await
            .map_err(|_| OperationError::Runtime)?,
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
}

async fn stage_switch(
    data: DataDir,
    instance: ContentInstance,
    selection: ContentSelection,
    version: VersionRef,
    enabled: BTreeSet<ProjectRef>,
) -> Result<Result<StagedReplacement, SwitchOutcome>, ContentError> {
    listing::read_profile(&instance)?;
    let cache = Cache::read(instance.directory())?;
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
    let downloader = for_pack(data.clone(), origins);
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
