// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_core::desktop::instance_model::InstanceId;
use axlauncher_core::desktop::settings::MinecraftRoot;
use axlauncher_ui::{App, Context, EventEmitter};

use super::{Discover, Output, ProjectKind, Provider};
use crate::modpacks::attempts::DiscoverPack;

pub(crate) enum DiscoverEvent {
    InstallModpack(DiscoverPack),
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
    pub(crate) fn set_modpack_context(
        &mut self,
        roots: Vec<MinecraftRoot>,
        linked: Vec<LinkedPack>,
        cx: &mut Context<'_, Self>,
    ) {
        self.modpack_destination = self
            .modpack_destination
            .take()
            .filter(|root| roots.contains(root));
        self.modpack_roots = roots;
        self.linked_packs = linked;
        cx.notify();
    }

    pub(super) fn select_modpack_destination(
        &mut self,
        destination: Option<MinecraftRoot>,
        cx: &mut Context<'_, Self>,
    ) {
        self.modpack_destination = destination.filter(|root| self.modpack_roots.contains(root));
        cx.notify();
    }

    pub(super) fn modpack_view(&self, cx: &App) -> bool {
        self.instance_search().is_none()
            && (self.kind(cx) == Some(ProjectKind::Modpack)
                || matches!(&self.output, Some(Output::Project(output)) if output.project.kinds.contains(&ProjectKind::Modpack)))
    }

    pub(super) fn request_pack_install(&self, pack: &DiscoverPack, cx: &mut Context<'_, Self>) {
        if self.paths.is_some() && !self.modpack_attempts.read(cx).catalog_pending(pack) {
            cx.emit(DiscoverEvent::InstallModpack(pack.clone()));
        }
    }
}

pub(crate) fn suggest_folder(name: &str, folders: &BTreeSet<String>) -> String {
    if !folders.contains(&name.to_lowercase()) {
        return name.to_owned();
    }
    (2..)
        .map(|number| format!("{name} ({number})"))
        .find(|suggestion| !folders.contains(&suggestion.to_lowercase()))
        .unwrap_or_else(|| name.to_owned())
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/discover/modpack.rs"]
mod tests;
