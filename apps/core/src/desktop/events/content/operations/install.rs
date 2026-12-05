// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, path::Path};

use axlauncher_download_spi::{FileDownloader, PackOrigins};
use axlauncher_state::profile::{
    self, ContentAddition, ContentChangeError, ContentChangeSet, ContentDestination,
    ContentFileError, ContentStage,
};
use axlauncher_storage::DataDir;

use crate::desktop::downloads::{StageKind, TaskStages};

use super::super::{
    ContentInstance, OperationError, OperationOutcome, ProjectRef,
    adapters::spawn_remote,
    seed::seed_installed,
    transfers::{mod_downloader, stage_in_selection_order},
};
use super::{ContentWriter, plan::ContentPlan};

#[derive(Debug, PartialEq, Eq)]
pub struct ContentInstallReport {
    pub installed: Vec<ProjectRef>,
    pub enabled: Vec<ProjectRef>,
    pub satisfied: Vec<ProjectRef>,
}

pub(in crate::desktop::events::content) struct StagedInstall {
    plan: ContentPlan,
    directory: Option<ContentStage>,
}

pub(super) async fn prepare_install(
    data: DataDir,
    instance: ContentInstance,
    plan: ContentPlan,
    stages: TaskStages,
) -> Result<StagedInstall, OperationError> {
    spawn_remote(Err(OperationError::Runtime), move || {
        stage_install(data, instance, plan, stages)
    })
    .await
    .map_err(|_| OperationError::Runtime)?
}

async fn stage_install(
    data: DataDir,
    instance: ContentInstance,
    plan: ContentPlan,
    stages: TaskStages,
) -> Result<StagedInstall, OperationError> {
    if !plan.unresolved().is_empty() {
        return Err(OperationError::Unresolved);
    }
    validate_target(&instance, &plan)?;
    check_names(&plan)?;
    let stage = stages.stage(StageKind::ContentFiles);
    stage.start();
    stage.set_expected(plan.downloads().len(), plan.total_bytes());
    if plan.downloads().is_empty() {
        return Ok(StagedInstall {
            plan,
            directory: None,
        });
    }
    let directory = instance
        .files(&data)
        .and_then(|files| files.stage())
        .map_err(file_failure)?;
    let cancel = stages.cancellation();
    let modern = stage
        .pack_downloader(&data, PackOrigins::Modrinth)
        .with_cancellation(cancel.clone());
    let forge = stage
        .pack_downloader(&data, PackOrigins::CurseForge)
        .with_cancellation(cancel);
    let _lease = modern.hold();
    download_all(&plan, directory.path(), [&modern, &forge]).await?;
    Ok(StagedInstall {
        plan,
        directory: Some(directory),
    })
}

async fn download_all(
    plan: &ContentPlan,
    directory: &Path,
    downloaders: [&impl FileDownloader; 2],
) -> Result<(), OperationError> {
    let downloaded = stage_in_selection_order(plan.downloads(), |item| async move {
        let source = &item.download;
        let downloader =
            mod_downloader(downloaders, source.origins).ok_or(OperationError::Unresolved)?;
        source
            .download(downloader, &directory.join(&item.file_name))
            .await
            .map_err(|error| {
                tracing::debug!(%error, "content installation download failed");
                OperationError::Runtime
            })
    })
    .await;
    downloaded.into_iter().collect()
}

impl ContentWriter {
    pub(super) fn commit_install(
        &self,
        instance: &ContentInstance,
        staged: StagedInstall,
    ) -> Result<(ContentInstallReport, OperationOutcome), OperationError> {
        let _hold = self.tasks.hold_mutation(instance.game_directory())?;
        validate_target(instance, &staged.plan)?;
        let files = instance.files(&self.data).map_err(file_failure)?;
        staged.apply(&files)?;
        drop(files);
        seed_installed(
            &self.data,
            staged
                .plan
                .downloads()
                .iter()
                .map(|item| (item.record.clone(), item.download.clone())),
        );
        let report = staged.report();
        let succeeded = report.installed.len() + report.enabled.len();
        Ok((
            report,
            OperationOutcome::Completed {
                succeeded,
                failed: 0,
            },
        ))
    }
}

impl StagedInstall {
    fn apply(&self, files: &profile::ContentFiles) -> Result<(), OperationError> {
        let paths: Vec<_> = self
            .plan
            .downloads()
            .iter()
            .map(|item| {
                let stage = self.directory.as_ref().ok_or(OperationError::Runtime)?;
                Ok(stage.path().join(&item.file_name))
            })
            .collect::<Result<_, OperationError>>()?;
        let additions: Vec<_> = self
            .plan
            .downloads()
            .iter()
            .zip(&paths)
            .map(|(item, path)| ContentAddition {
                staged: path,
                file_name: &item.file_name,
            })
            .collect();
        let enables: Vec<_> = self
            .plan
            .enables()
            .map(|(_, path)| path.to_owned())
            .collect();
        files
            .apply(ContentChangeSet {
                destination: ContentDestination::Mods,
                basis: self.plan.basis(),
                additions: &additions,
                enables: &enables,
            })
            .map_err(|error| match error {
                ContentChangeError::Stale => OperationError::Stale,
                ContentChangeError::TargetExists => OperationError::TargetExists,
                error => {
                    tracing::warn!(%error, "could not commit content change set");
                    OperationError::Runtime
                }
            })
    }

    fn report(&self) -> ContentInstallReport {
        ContentInstallReport {
            installed: self
                .plan
                .downloads()
                .iter()
                .map(|item| item.record.project.clone())
                .collect(),
            enabled: self
                .plan
                .enables()
                .map(|(project, _)| project.clone())
                .collect(),
            satisfied: self
                .plan
                .satisfied()
                .map(|(project, _)| project.clone())
                .collect(),
        }
    }
}

fn check_names(plan: &ContentPlan) -> Result<(), OperationError> {
    let mut names = BTreeSet::new();
    for item in plan.downloads() {
        if !ContentDestination::Mods.accepts(&item.file_name)
            || !names.insert(item.file_name.to_lowercase())
        {
            return Err(OperationError::TargetExists);
        }
    }
    Ok(())
}

fn validate_target(instance: &ContentInstance, plan: &ContentPlan) -> Result<(), OperationError> {
    if instance.target()?.as_ref() != Some(plan.target()) {
        return Err(OperationError::Stale);
    }
    Ok(())
}

fn file_failure(error: ContentFileError) -> OperationError {
    match error {
        ContentFileError::InstanceChanged => OperationError::InstanceChanged,
        ContentFileError::InUse => OperationError::Running,
        error => {
            tracing::warn!(%error, "could not access instance content files");
            OperationError::Runtime
        }
    }
}

#[cfg(test)]
#[path = "../../../../../../../tests/apps/core/src/desktop/events/content/operations/install.rs"]
mod tests;
