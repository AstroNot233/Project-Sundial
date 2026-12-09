// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::{
    content_catalog::{ProjectKind, ProjectSummary, Provider, ReleaseChannel, VersionSummary},
    instance_model::InstanceId,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, Button, Context, DesignIcon, ElementId, IntoElement, compact_secondary_button,
    h_flex, list_meta, v_flex,
};

use crate::{
    i18n::{interpolate, tr},
    modpacks::catalog_install::CatalogProject,
};

use super::super::DiscoverEvent;
use super::super::project_labels::primary_name;
use super::Discover;

impl Discover {
    pub(super) fn project_modpack_button(
        &self,
        project: &ProjectSummary,
        cx: &Context<'_, Self>,
    ) -> Option<Button> {
        (self.instance_search().is_none() && project.kinds.contains(&ProjectKind::Modpack))
            .then(|| self.pack_install_button(project, None, cx))
    }

    pub(super) fn project_modpack_action(
        &self,
        project: &ProjectSummary,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let install = self.project_modpack_button(project, cx)?;
        Some(
            v_flex()
                .gap_2()
                .items_start()
                .child(install)
                .children(self.linked_pack_notice(project, cx))
                .into_any_element(),
        )
    }

    pub(super) fn pack_install_button(
        &self,
        project: &ProjectSummary,
        version: Option<&VersionSummary>,
        cx: &Context<'_, Self>,
    ) -> Button {
        let id = ElementId::Name(
            match version {
                Some(entry) => format!("catalog-install-pack-version:{}", entry.id),
                None => format!("catalog-install-pack:{}", project.id),
            }
            .into(),
        );
        let name = primary_name(project, cx).to_owned();
        if self.provider == Provider::BbsMc {
            return self.cloud_download_button(id, project.id.clone(), name, version, cx);
        }
        let pack = CatalogProject {
            provider: self.provider,
            project_id: project.id.clone(),
            preferred: version.cloned(),
            name,
        };
        compact_secondary_button(id, self.paths.is_none(), cx)
            .label(tr(cx, "modpack-install.open"))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(DiscoverEvent::OpenModpackInstall(Box::new(pack.clone())));
            }))
    }

    fn linked_pack_notice(
        &self,
        project: &ProjectSummary,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let mut links = self
            .linked_packs
            .iter()
            .filter(|pack| pack.provider == self.provider && pack.project_id == project.id);
        let first = links.next()?;
        let (count, upgrade) = links.fold((1, first.upgrade), |(count, upgrade), link| {
            (count + 1, upgrade.or(link.upgrade))
        });
        let label = if count == 1 {
            interpolate(
                tr(cx, "modpack-panel.installed"),
                &[("name", &first.name), ("version", &first.version_label)],
            )
        } else {
            interpolate(
                tr(cx, "modpack-panel.installed-many"),
                &[("count", &count.to_string())],
            )
        };
        Some(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(list_meta(Some(DesignIcon::Package.into()), label, cx))
                .children(upgrade.map(|id| Self::upgrade_button(id, cx)))
                .into_any_element(),
        )
    }

    fn upgrade_button(id: InstanceId, cx: &Context<'_, Self>) -> Button {
        compact_secondary_button("modpack-update-instance", false, cx)
            .label(tr(cx, "modpack-panel.update-instance"))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(DiscoverEvent::UpgradeInstance(id))))
    }
}

pub(super) fn channel_label(channel: Option<ReleaseChannel>, cx: &App) -> Option<&'static str> {
    Some(tr(
        cx,
        match channel? {
            ReleaseChannel::Release => "discover.channel.release",
            ReleaseChannel::Beta => "discover.channel.beta",
            ReleaseChannel::Alpha => "discover.channel.alpha",
        },
    ))
}

pub(super) fn games(version: &VersionSummary, limit: usize, cx: &App) -> String {
    let mut games = version
        .game_versions
        .iter()
        .take(limit)
        .cloned()
        .collect::<Vec<_>>()
        .join(tr(cx, "discover.list-separator"));
    if version.game_versions.len() > limit {
        games.push_str(&format!(" +{}", version.game_versions.len() - limit));
    }
    games
}
