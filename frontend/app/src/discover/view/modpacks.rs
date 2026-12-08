// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::{
    content_catalog::{ProjectKind, ProjectSummary, ReleaseChannel, VersionSummary},
    instance_model::InstanceId,
    modpacks::ModpackClient,
    settings::MinecraftRoot,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    Anchor, AnyElement, App, Button, Context, DesignIcon, ElementId, IconName, IntoElement,
    QuietMenu, QuietMenuItem, Window, compact_secondary_button, filter_button, h_flex, list_meta,
    quiet_dropdown, v_flex,
};

use crate::{
    i18n::{interpolate, tr},
    modpacks::attempts::DiscoverPack,
};

use super::super::DiscoverEvent;
use super::{Discover, primary_name};

impl Discover {
    pub(super) fn modpack_destination_button(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        if self.modpack_roots.is_empty() || !self.modpack_view(cx) {
            return None;
        }
        let selected = self.modpack_destination.clone();
        let roots = self.modpack_roots.clone();
        let label = tr(cx, "content-cart.install-to");
        let current = selected
            .as_ref()
            .map(destination_title)
            .unwrap_or_else(|| tr(cx, "settings.workspace.label").into());
        let tooltip = selected
            .as_ref()
            .map_or_else(|| current.clone(), |root| root.path().display().to_string());
        let select: SelectDestination = Rc::new(cx.listener(
            |view, destination: &Option<MinecraftRoot>, _, cx| {
                view.select_modpack_destination(destination.clone(), cx)
            },
        ));
        Some(quiet_dropdown(
            filter_button("catalog-modpack-destination", IconName::ChevronDown, cx)
                .label(format!("{label} {current}"))
                .tooltip(tooltip),
            Anchor::TopLeft,
            false,
            move |menu, _, cx| destination_menu(menu, &roots, selected.as_ref(), &select, cx),
        ))
    }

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
        let pack = DiscoverPack {
            provider: self.provider,
            project_id: project.id.clone(),
            version_id: version.map(|entry| entry.id.clone()),
            name: primary_name(project, cx).to_owned(),
            destination: self
                .modpack_destination
                .as_ref()
                .filter(|_| self.modpack_view(cx))
                .cloned(),
        };
        let id = ElementId::Name(
            match version {
                Some(entry) => format!("catalog-install-pack-version:{}", entry.id),
                None => format!("catalog-install-pack:{}", project.id),
            }
            .into(),
        );
        let pending = self.modpack_attempts.read(cx).catalog_pending(&pack);
        let available =
            version.is_none_or(|entry| ModpackClient::can_install_version(self.provider, entry));
        let label = if pending {
            "discover.modpack.in-downloads"
        } else {
            "modpacks.install"
        };
        let button =
            compact_secondary_button(id, self.paths.is_none() || pending || !available, cx)
                .label(tr(cx, label))
                .on_click(cx.listener(move |view, _, _, cx| {
                    cx.stop_propagation();
                    view.request_pack_install(&pack, cx);
                }));
        if available {
            button
        } else {
            button.tooltip(tr(cx, "discover.download-unavailable"))
        }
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
                .children(upgrade.map(|id| upgrade_button(id, cx)))
                .into_any_element(),
        )
    }
}

type SelectDestination = Rc<dyn Fn(&Option<MinecraftRoot>, &mut Window, &mut App)>;

fn destination_title(root: &MinecraftRoot) -> String {
    root.path()
        .file_name()
        .unwrap_or(root.path().as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn destination_menu(
    menu: QuietMenu,
    roots: &[MinecraftRoot],
    selected: Option<&MinecraftRoot>,
    select: &SelectDestination,
    cx: &App,
) -> QuietMenu {
    let workspace = destination_item(
        tr(cx, "settings.workspace.label").into(),
        None,
        selected.is_none(),
        select,
    );
    roots.iter().fold(menu.item(workspace), |menu, root| {
        menu.item(destination_item(
            root.path().display().to_string(),
            Some(root.clone()),
            selected == Some(root),
            select,
        ))
    })
}

fn destination_item(
    label: String,
    root: Option<MinecraftRoot>,
    checked: bool,
    select: &SelectDestination,
) -> QuietMenuItem {
    let select = select.clone();
    QuietMenuItem::new(label)
        .checked(checked)
        .on_click(move |window, cx| select(&root, window, cx))
}

fn upgrade_button(id: InstanceId, cx: &Context<'_, Discover>) -> Button {
    compact_secondary_button("modpack-update-instance", false, cx)
        .label(tr(cx, "modpack-panel.update-instance"))
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(DiscoverEvent::UpgradeInstance(id))))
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
