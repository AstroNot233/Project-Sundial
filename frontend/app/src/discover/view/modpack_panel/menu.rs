// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::{content_catalog::PageCursor, settings::MinecraftRoot};
use axlauncher_ui::{
    Anchor, AnyElement, App, Context, IconName, QuietMenu, QuietMenuItem, WeakEntity,
    cart_field_trigger, px, quiet_dropdown,
};

use super::{Discover, version_detail};
use crate::discover::modpack::VersionList;
use crate::i18n::tr;

/// The menu fits the panel's content width.
const VERSION_MENU_WIDTH: axlauncher_ui::Pixels = px(268.);
/// Longer version lists scroll inside the menu.
const VERSION_MENU_HEIGHT: axlauncher_ui::Pixels = px(360.);

impl Discover {
    pub(super) fn version_trigger(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let (empty, next) = match &self.modpack.versions {
            VersionList::Failed(error) => return self.version_error(error, cx),
            VersionList::Loading => ("modpack-panel.versions-loading", None),
            VersionList::Idle => ("modpack-panel.version-none", None),
            VersionList::Ready(page) => ("discover.no-versions", page.next.clone()),
        };
        let (number, detail) = match self.modpack.selected() {
            Some(version) => (
                version.number.clone(),
                Some(version_detail(version, false, cx).into()),
            ),
            None => (tr(cx, empty).to_owned(), None),
        };
        let options = self
            .modpack
            .visible()
            .map(|item| {
                (
                    item.number.clone(),
                    version_detail(item, true, cx),
                    item.id.clone(),
                )
            })
            .collect::<Vec<_>>();
        let selected = self.modpack.selected().map(|item| item.id.clone());
        let disabled = options.is_empty() && next.is_none();
        let trigger = cart_field_trigger("modpack-panel-version", number, detail, disabled, cx);
        let view = cx.entity().downgrade();
        quiet_dropdown(
            trigger,
            Anchor::TopLeft,
            disabled,
            move |menu, window, cx| {
                let menu = menu
                    .searchable(tr(cx, "modpack-panel.version-search"), window, cx)
                    .scrollable(true)
                    .max_h(VERSION_MENU_HEIGHT)
                    .min_w(VERSION_MENU_WIDTH)
                    .section(tr(cx, "modpack-panel.version"));
                version_items(
                    menu,
                    &options,
                    selected.as_deref(),
                    next.as_ref(),
                    &view,
                    cx,
                )
            },
        )
    }
}

fn version_items(
    mut menu: QuietMenu,
    versions: &[(String, String, String)],
    selected: Option<&str>,
    next: Option<&PageCursor>,
    discover: &WeakEntity<Discover>,
    cx: &App,
) -> QuietMenu {
    for (label, detail, id) in versions {
        let view = discover.clone();
        let checked = selected == Some(id);
        let id = id.clone();
        menu = menu.item(
            QuietMenuItem::new(label.clone())
                .subtitle(detail.clone())
                .checked(checked)
                .on_click(move |_, cx| select_version(&view, &id, cx)),
        );
    }
    let Some(next) = next.cloned() else {
        return menu;
    };
    let view = discover.clone();
    menu.separator().item(
        QuietMenuItem::new(tr(cx, "modpack-panel.load-more"))
            .icon(IconName::ArrowDown)
            .on_click(move |window, cx| {
                if let Err(error) = view.update(cx, |view, cx| {
                    view.load_pack_versions(Some(next.clone()), window, cx)
                }) {
                    tracing::debug!(%error, "modpack version page arrived after Discover closed");
                }
            }),
    )
}

pub(super) fn destination_items(
    mut menu: QuietMenu,
    choices: &[(String, Option<MinecraftRoot>)],
    selected: Option<&MinecraftRoot>,
    discover: &WeakEntity<Discover>,
) -> QuietMenu {
    for (name, destination) in choices {
        let view = discover.clone();
        let checked = destination.as_ref() == selected;
        let destination = destination.clone();
        menu = menu.item(
            QuietMenuItem::new(name.clone())
                .checked(checked)
                .on_click(move |_, cx| select_destination(&view, destination.clone(), cx)),
        );
    }
    menu
}

fn select_version(view: &WeakEntity<Discover>, id: &str, cx: &mut App) {
    if let Err(error) = view.update(cx, |view, cx| view.select_pack_version(id.to_owned(), cx)) {
        tracing::debug!(%error, "modpack version selection arrived after Discover closed");
    }
}

fn select_destination(
    view: &WeakEntity<Discover>,
    destination: Option<MinecraftRoot>,
    cx: &mut App,
) {
    if let Err(error) = view.update(cx, |view, cx| view.select_pack_destination(destination, cx)) {
        tracing::debug!(%error, "modpack destination selection arrived after Discover closed");
    }
}
