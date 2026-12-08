// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_domain::pack::PackLink;
use axlauncher_modpack::Pack;
use axlauncher_scheduler_backend::CommandContext;
use axlauncher_state::{MinecraftRoot, profile::ProfileFolderName};
use axlauncher_storage::DataDir;

use super::{
    ModpackInstallError, ModpackOptionView, ModpackProgressEvent, archive::PackArchive,
    command::plan_pack, install::PendingInstall, types::selected_options,
};
use crate::desktop::{curseforge::DesktopCurseForge, downloads::TaskOwner};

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
}

impl AwaitingOptions {
    pub(super) async fn plan(
        mut self,
        folder: ProfileFolderName,
        choices: BTreeSet<String>,
        context: &CommandContext<ModpackProgressEvent>,
    ) -> Result<PendingInstall, ModpackInstallError> {
        let pack = self.catalog.archive.pack();
        let selected = selected_options(pack, &choices)?;
        self.owner.resume();
        let plan = plan_pack(pack, &selected, self.automatic, context, &self.owner).await?;
        let mut pending =
            PendingInstall::new(self.data, folder, plan, self.minecraft, self.owner).await?;
        self.catalog.link.options = choices;
        pending.set_catalog(self.catalog);
        Ok(pending)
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
