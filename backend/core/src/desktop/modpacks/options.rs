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
    catalog::{self, CatalogPack},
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
        let mut plan = plan_pack(pack, &selected, self.automatic, context, &self.owner).await?;
        super::identify::files::identify_plan(&self.data, &mut plan, &self.owner.cancellation())
            .await?;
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

pub(super) async fn upgrade_defaults(
    waiting: &AwaitingOptions,
    installed: &PackLink,
    old: &axlauncher_domain::pack::PackLock,
) -> Result<BTreeSet<String>, ModpackInstallError> {
    use super::identify::files::resolve;
    let options = waiting.catalog.archive.pack().optional_files();
    let exact: BTreeSet<_> = options
        .iter()
        .map(|option| option.id().key())
        .filter(|key| installed.options.contains(*key))
        .map(str::to_owned)
        .collect();
    let remaining: BTreeSet<_> = installed.options.difference(&exact).cloned().collect();
    if remaining.is_empty() || options.is_empty() {
        return Ok(exact);
    }
    let inputs = old.files.values().filter(|file| {
        file.option
            .as_deref()
            .is_some_and(|key| remaining.contains(key))
    });
    let hashes = inputs
        .clone()
        .filter(|file| {
            file.origin.is_none()
                && installed.project.platform()
                    == Some(axlauncher_domain::content::Platform::Modrinth)
        })
        .map(|file| file.sha1.as_str())
        .chain(options.iter().filter_map(|option| option.modrinth_sha1()));
    let origins = resolve(&waiting.data, hashes, &waiting.owner.cancellation()).await?;
    let selected = inputs.filter_map(|file| {
        file.origin
            .as_ref()
            .or_else(|| origins.get(&file.sha1.to_ascii_lowercase()))
            .map(|(project, _)| project.clone())
    });
    Ok(carry_selections(exact, options, selected, &origins))
}

fn carry_selections(
    mut exact: BTreeSet<String>,
    options: &[axlauncher_modpack::OptionalFile],
    selected: impl Iterator<Item = axlauncher_domain::content::ProjectRef>,
    origins: &super::identify::files::Origins,
) -> BTreeSet<String> {
    use axlauncher_domain::content::{Platform, ProjectRef};
    let mut by_project = BTreeMap::new();
    for (project, id) in options.iter().filter_map(|option| {
        let project = option
            .curseforge_project()
            .map(|id| ProjectRef::new(Platform::CurseForge, id))
            .or_else(|| {
                option
                    .modrinth_sha1()
                    .and_then(|hash| origins.get(hash))
                    .map(|(project, _)| project.clone())
            })?;
        Some((project, option.id().key()))
    }) {
        by_project
            .entry(project)
            .and_modify(|key| *key = None)
            .or_insert(Some(id));
    }
    exact.extend(
        selected
            .filter_map(|project| by_project.get(&project).copied().flatten())
            .map(str::to_owned),
    );
    exact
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
    pack: &'a CatalogPack,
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
            source = catalog::resolve(&data, pack, &task) => source.map_err(ModpackInstallError::Preparation)?,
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
