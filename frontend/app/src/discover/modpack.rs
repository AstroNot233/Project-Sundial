// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::instance_model::InstanceId;
use axlauncher_ui::{App, Context, EventEmitter};

use super::{Discover, Output, ProjectKind, Provider};
use crate::modpacks::catalog_versions::CatalogProject;

pub(crate) enum DiscoverEvent {
    OpenModpackInstall(Box<CatalogProject>),
    UpgradeInstance(InstanceId),
}

impl EventEmitter<DiscoverEvent> for Discover {}

pub(crate) struct LinkedPack {
    pub(crate) provider: Provider,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) version_label: String,
    pub(crate) upgrade: Option<InstanceId>,
}

impl Discover {
    pub(crate) fn set_linked_packs(&mut self, linked: Vec<LinkedPack>, cx: &mut Context<'_, Self>) {
        self.linked_packs = linked;
        cx.notify();
    }

    pub(super) fn modpack_view(&self, cx: &App) -> bool {
        self.instance_search().is_none()
            && (self.kind(cx) == Some(ProjectKind::Modpack)
                || matches!(&self.output, Some(Output::Project(output)) if output.project.kinds.contains(&ProjectKind::Modpack)))
    }
}
