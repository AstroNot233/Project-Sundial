// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::content_catalog::{
    ProjectKind, ProjectSummary, ReleaseChannel, VersionSummary,
};
use axlauncher_core::desktop::instance_model::InstanceId;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, Anchor, AnyElement, App, Context, DesignIcon, Disableable, Div, ElementId, Icon,
    IconName, IntoElement, NoteTone, Window, add_button, cart_caption, cart_field,
    cart_field_trigger, cart_install_button, cart_instance_meta, cart_note, cart_pack_summary,
    cart_panel, cart_remove_button, cart_section, compact_secondary_button, h_flex, px,
    quiet_checkbox, quiet_dropdown, secondary_button, text_input, v_flex,
};

use crate::i18n::{interpolate, tr};
use crate::modpacks::{mib_number, options_list::check_state};

use super::super::{Discover, DiscoverEvent, instance::loader_label, project_icon::icon_image};

#[path = "modpack_panel/list.rs"]
mod list;
#[path = "modpack_panel/menu.rs"]
mod menu;
use menu::destination_items;

/// Matches the install button when inline option selection owns the primary action.
const INSTALL_HEIGHT: axlauncher_ui::Pixels = px(34.);

impl Discover {
    pub(super) fn render_modpack_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        cart_panel(cx)
            .h_full()
            .child(self.pack_form(window, cx))
            .child(self.pack_task_list(window, cx))
            .into_any_element()
    }

    fn pack_form(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let name = text_input(&self.modpack.name, false, cx)
            .id("modpack-panel-name")
            .aria_label(tr(cx, "modpacks.folder-name"));
        let version = self.version_trigger(cx);
        let summary = self.pack_summary(window, cx);
        let prerelease = self.prerelease_control(window, cx);
        cart_section()
            .child(cart_caption(tr(cx, "modpack-panel.caption"), cx))
            .child(summary)
            .children(self.installed_pack(cx))
            .child(cart_field(tr(cx, "modpack-panel.version"), version, cx))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .child(prerelease)
                    .children(self.archive_size(cx)),
            )
            .child(cart_field(tr(cx, "modpacks.folder-name"), name, cx))
            .child(self.folder_note(cx))
            .children(self.pack_destination(cx))
            .child(self.pack_install_button(cx))
            .when(self.modpack.duplicate(cx), |form| {
                form.child(cart_note(
                    tr(cx, "modpack-panel.already-running"),
                    NoteTone::Muted,
                    None,
                    cx,
                ))
            })
    }

    fn pack_summary(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let clear = cart_remove_button("modpack-panel-clear", tr(cx, "modpack-panel.clear"), cx)
            .disabled(self.modpack.chosen.is_none())
            .on_click(cx.listener(|view, _, _, cx| {
                view.modpack.clear();
                cx.notify();
            }));
        let Some(pack) = &self.modpack.chosen else {
            return cart_pack_summary(
                Icon::new(DesignIcon::Package).text_color(cx.theme().muted_foreground),
                tr(cx, "modpack-panel.empty-title"),
                cart_note(
                    tr(cx, "modpack-panel.empty-hint"),
                    NoteTone::Muted,
                    None,
                    cx,
                ),
                Some(clear),
                cx,
            );
        };
        let images = self.renderer.images(cx);
        let icon = icon_image(pack.icon_url.as_deref(), &images, window, cx);
        let meta = self.modpack.selected().map_or_else(
            || cart_instance_meta("", "", tr(cx, "modpack-panel.loading-meta"), cx),
            |version| {
                let loader = version
                    .loaders
                    .first()
                    .map(String::as_str)
                    .unwrap_or_default();
                cart_instance_meta(
                    loader,
                    loader_label(loader).to_owned(),
                    games(version, 1, cx),
                    cx,
                )
            },
        );
        cart_pack_summary(icon, pack.name.clone(), meta, Some(clear), cx)
    }

    fn installed_pack(&self, cx: &Context<'_, Self>) -> Option<Div> {
        let chosen = self.modpack.chosen.as_ref()?;
        let mut links = self.modpack.linked.iter().filter(|pack| {
            pack.provider == chosen.provider && pack.project_id == chosen.project_id
        });
        let first = links.next()?;
        let (count, upgrade) = links.fold((1, first.upgrade), |(count, upgrade), entry| {
            (count + 1, upgrade.or(entry.upgrade))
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
            v_flex()
                .gap_2()
                .items_start()
                .child(cart_note(
                    label,
                    NoteTone::Accent,
                    Some(Icon::new(IconName::Info)),
                    cx,
                ))
                .children(upgrade.map(|id| upgrade_instance_button(id, cx))),
        )
    }

    pub(super) fn version_error(&self, error: &str, cx: &Context<'_, Self>) -> AnyElement {
        v_flex()
            .gap_2()
            .child(cart_note(
                error.to_owned(),
                NoteTone::Danger,
                Some(Icon::new(IconName::TriangleAlert)),
                cx,
            ))
            .child(
                compact_secondary_button("modpack-panel-versions-retry", false, cx)
                    .label(tr(cx, "modpack-panel.retry"))
                    .on_click(
                        cx.listener(|view, _, window, cx| {
                            view.load_pack_versions(None, window, cx)
                        }),
                    ),
            )
            .into_any_element()
    }

    fn prerelease_control(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let change = cx.listener(|view, state: &axlauncher_ui::CheckboxState, _, cx| {
            view.show_prerelease(*state == axlauncher_ui::CheckboxState::Checked, cx)
        });
        quiet_checkbox(
            "modpack-panel-prerelease",
            tr(cx, "modpack-panel.show-prerelease"),
            check_state(self.modpack.shows_prerelease()),
            !self.modpack.has_release(),
            window,
            cx,
        )
        .on_change(move |state, _, window, cx| change(&state, window, cx))
        .into_any_element()
    }

    fn archive_size(&self, cx: &App) -> Option<Div> {
        let files = &self.modpack.selected()?.files;
        let size = files
            .iter()
            .find(|file| file.is_primary())
            .or_else(|| files.first())?
            .size();
        Some(cart_note(
            interpolate(tr(cx, "modpack-panel.size"), &[("size", &mib_number(size))]),
            NoteTone::Muted,
            None,
            cx,
        ))
    }

    fn folder_note(&self, cx: &App) -> Div {
        match self.modpack.folder(cx) {
            Ok(folder) => cart_note(
                interpolate(
                    tr(cx, "modpack-panel.folder-preview"),
                    &[("folder", &folder)],
                ),
                NoteTone::Muted,
                None,
                cx,
            ),
            Err(error) => cart_note(
                error,
                NoteTone::Danger,
                Some(Icon::new(IconName::TriangleAlert)),
                cx,
            ),
        }
    }

    fn pack_destination(&self, cx: &Context<'_, Self>) -> Option<Div> {
        if self.modpack.roots.is_empty() {
            return None;
        }
        let selected = self.modpack.destination.clone();
        let choices = std::iter::once((tr(cx, "settings.workspace.label").to_owned(), None))
            .chain(
                self.modpack
                    .roots
                    .iter()
                    .cloned()
                    .map(|root| (root.path().display().to_string(), Some(root))),
            )
            .collect::<Vec<_>>();
        let label = choices
            .iter()
            .find(|(_, destination)| *destination == selected)
            .map(|(name, _)| name.clone())
            .unwrap_or_default();
        let view = cx.entity().downgrade();
        let button = cart_field_trigger("modpack-panel-destination", label, None, false, cx);
        let control = quiet_dropdown(button, Anchor::TopLeft, false, move |menu, _, _| {
            destination_items(menu, &choices, selected.as_ref(), &view)
        });
        Some(cart_field(
            tr(cx, "instances.create.destination"),
            control,
            cx,
        ))
    }

    fn pack_install_button(&self, cx: &Context<'_, Self>) -> AnyElement {
        let disabled = self.paths.is_none()
            || self.modpack.chosen.is_none()
            || self.modpack.selected().is_none()
            || self.modpack.folder(cx).is_err()
            || self.modpack.duplicate(cx);
        let label = tr(cx, "modpacks.install");
        let button = if self.focused_options(cx).is_some() {
            secondary_button("modpack-panel-install", disabled, cx)
                .h(INSTALL_HEIGHT)
                .label(label)
        } else {
            cart_install_button("modpack-panel-install", label, disabled, cx)
        };
        button
            .w_full()
            .on_click(cx.listener(|view, _, _, cx| view.request_pack_install(cx)))
            .into_any_element()
    }

    pub(super) fn is_chosen_pack(&self, project: &str) -> bool {
        self.modpack
            .chosen
            .as_ref()
            .is_some_and(|chosen| chosen.provider == self.provider && chosen.project_id == project)
    }

    pub(super) fn search_modpack_action(
        &self,
        index: usize,
        project: &ProjectSummary,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        (self.modpack_panel_open(cx) && project.kinds.contains(&ProjectKind::Modpack))
            .then(|| self.pack_choose_button(("catalog-modpack-choose", index).into(), project, cx))
    }

    pub(super) fn project_modpack_action(
        &self,
        project: &ProjectSummary,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        (self.instance_search().is_none() && project.kinds.contains(&ProjectKind::Modpack)).then(
            || {
                h_flex()
                    .gap_2()
                    .child(self.pack_choose_button(
                        "catalog-project-modpack-choose".into(),
                        project,
                        cx,
                    ))
                    .into_any_element()
            },
        )
    }

    fn pack_choose_button(
        &self,
        id: ElementId,
        project: &ProjectSummary,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let chosen = self.is_chosen_pack(&project.id);
        let project = project.clone();
        add_button(id, false, chosen, cx)
            .label(tr(
                cx,
                if chosen {
                    "discover.modpack.chosen"
                } else {
                    "discover.modpack.choose"
                },
            ))
            .on_click(cx.listener(move |view, _, window, cx| {
                cx.stop_propagation();
                view.choose_modpack(&project, None, window, cx);
            }))
            .into_any_element()
    }
}

fn upgrade_instance_button(id: InstanceId, cx: &Context<'_, Discover>) -> axlauncher_ui::Button {
    compact_secondary_button("modpack-panel-update-instance", false, cx)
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

pub(super) fn version_detail(version: &VersionSummary, with_date: bool, cx: &App) -> String {
    let game = games(version, 1, cx);
    let game = (!game.is_empty()).then_some(game.as_str());
    let loader = version.loaders.first().map(|value| loader_label(value));
    let date = with_date
        .then(|| {
            version
                .date
                .as_deref()
                .map(|date| date.split('T').next().unwrap_or(date))
        })
        .flatten();
    [channel_label(version.channel, cx), game, loader, date]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(tr(cx, "modpack-panel.detail-separator"))
}
