// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_domain::pack::PackLink;
use axlauncher_modpack::Pack;
use axlauncher_scheduler_backend::{CommandContext, SchedulerError};
use axlauncher_state::{MinecraftRoot, profile::ProfileFolderName};
use axlauncher_storage::DataDir;

use super::{
    ModpackInstallError, ModpackOptionView, ModpackProgressEvent, archive::PackArchive,
    command::plan_pack, install::PendingInstall, types::selected_options,
};
use super::{
    archive,
    catalog::{self, Selection},
    command::progress,
};
use crate::desktop::{
    curseforge::DesktopCurseForge,
    downloads::{StageKind, TaskOwner},
};

pub(super) struct CatalogInstall {
    pub(super) link: PackLink,
    pub(super) archive: PackArchive,
}

pub(super) struct AwaitingOptions {
    pub(super) catalog: CatalogInstall,
    pub(super) data: DataDir,
    pub(super) minecraft: Option<(MinecraftRoot, String)>,
    pub(super) automatic: bool,
    pub(super) owner: TaskOwner,
    pub(super) options: Vec<ModpackOptionView>,
    pub(super) upgrade: Option<super::upgrade::UpgradeTarget>,
}

impl AwaitingOptions {
    pub(super) async fn plan(
        mut self,
        folder: ProfileFolderName,
        choices: BTreeSet<String>,
        context: &CommandContext<ModpackProgressEvent>,
        content: &crate::desktop::content::ContentClient,
    ) -> Result<super::command::Planned, ModpackInstallError> {
        let pack = self.catalog.archive.pack();
        let selected = selected_options(pack, &choices)?;
        self.owner.resume();
        let plan = plan_pack(pack, &selected, self.automatic, context, &self.owner).await?;
        self.catalog.link.options = choices;
        if let Some(target) = self.upgrade.take() {
            return super::upgrade::prepare_review(self, plan, target, content, context)
                .await
                .map(|review| super::command::Planned::Review(Box::new(review)));
        }
        let mut pending =
            PendingInstall::new(self.data, folder, plan, self.minecraft, self.owner).await?;
        pending.set_catalog(self.catalog);
        Ok(super::command::Planned::Install(Box::new(pending)))
    }
}

pub(super) async fn option_labels(pack: &Pack) -> Vec<ModpackOptionView> {
    let files = pack.optional_files();
    let projects = files
        .iter()
        .filter_map(|file| file.curseforge_project())
        .collect::<BTreeSet<_>>();
    let labels = load_labels(projects.into_iter().collect()).await;
    files
        .iter()
        .map(|file| {
            let project = file.curseforge_project();
            ModpackOptionView {
                id: file.id().key().to_owned(),
                label: project
                    .and_then(|id| labels.get(&id))
                    .map_or_else(|| file.label().to_owned(), String::clone),
                curseforge: project.is_some(),
            }
        })
        .collect()
}

async fn load_labels(projects: Vec<u32>) -> BTreeMap<u32, String> {
    if projects.is_empty() {
        return BTreeMap::new();
    }
    match DesktopCurseForge.get_mods(&projects).await {
        Ok(projects) => projects
            .into_iter()
            .map(|project| (project.id, project.name))
            .collect(),
        Err(error) => {
            tracing::warn!(%error, "could not load optional CurseForge project names");
            BTreeMap::new()
        }
    }
}

pub(super) fn fetch_catalog<'a>(
    data: DataDir,
    pack: &'a Selection,
    automatic: bool,
    minecraft: Option<(MinecraftRoot, String)>,
    owner: TaskOwner,
    context: &'a CommandContext<ModpackProgressEvent>,
) -> futures::future::BoxFuture<'a, Result<AwaitingOptions, ModpackInstallError>> {
    Box::pin(async move {
        let stage = owner.stages().stage(StageKind::PackArchive);
        stage.start();
        context.report(progress(&owner));
        let task = owner.cancellation();
        let source = tokio::select! {
            biased;
            () = context.cancellation().cancelled() => {
                task.cancel();
                return Err(SchedulerError::Cancelled.into());
            }
            () = task.cancelled() => return Err(SchedulerError::Cancelled.into()),
            source = resolve_archive(&data, pack, &task) => source.map_err(ModpackInstallError::Preparation)?,
        };
        let archive = archive::acquire(&data, &source, &owner, context).await?;
        stage.done();
        Ok(AwaitingOptions {
            catalog: CatalogInstall {
                link: source.link,
                archive,
            },
            data,
            minecraft,
            automatic,
            owner,
            options: Vec::new(),
            upgrade: None,
        })
    })
}

async fn resolve_archive(
    data: &DataDir,
    selection: &Selection,
    task: &axlauncher_worker::Cancellation,
) -> Result<catalog::ArchiveSource, String> {
    match selection {
        Selection::Exact(pack) => catalog::resolve(data, pack, task).await,
        Selection::Latest {
            provider,
            project_id,
        } => {
            let pack = catalog::latest::select(data, *provider, project_id, task).await?;
            catalog::resolve(data, &pack, task).await
        }
    }
}

pub(super) fn awaiting_labels<'a>(
    waiting: &'a AwaitingOptions,
    context: &'a CommandContext<ModpackProgressEvent>,
) -> futures::future::BoxFuture<'a, Result<Vec<super::ModpackOptionView>, ModpackInstallError>> {
    Box::pin(async move {
        let task = waiting.owner.cancellation();
        tokio::select! {
            biased;
            () = context.cancellation().cancelled() => {
                task.cancel();
                Err(SchedulerError::Cancelled.into())
            }
            () = task.cancelled() => Err(SchedulerError::Cancelled.into()),
            result = option_labels(waiting.catalog.archive.pack()) => Ok(result),
        }
    })
}
