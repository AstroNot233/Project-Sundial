// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, Context, DesignIcon, Entity, IconName, InputState, IntoElement, ListRowKind,
    TagKind, Window, div, filter_button, h_flex, launch_button, list_actions, list_art,
    list_game_version, list_group_header, list_group_toggle, list_icon_button, list_loader,
    list_meta, list_meta_line, list_primary, list_row, list_section_label, list_title,
    primary_button, search_input, secondary_button, tag, toolbar_divider, toolbar_surface, v_flex,
};

use super::{ComponentPreview, preview_group, preview_input, tr};

mod cards;
mod cart;
mod content;

/// Retained editors, selections and toggles for the list examples.
pub(super) struct ListPreview {
    library_search: Entity<InputState>,
    content_search: Entity<InputState>,
    cart_search: Entity<InputState>,
    selected_row: usize,
    group_expanded: bool,
    content_enabled: [bool; 3],
    content_checked: [bool; 3],
    resources_added: [bool; 2],
}

impl ListPreview {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            library_search: preview_input("component-preview.compact-search", window, cx),
            content_search: preview_input("component-preview.input", window, cx),
            cart_search: preview_input("component-preview.compact-search", window, cx),
            selected_row: 1,
            group_expanded: true,
            content_enabled: [true, true, false],
            content_checked: [false, true, false],
            resources_added: [true, false],
        }
    }
}

struct PreviewInstance {
    name: &'static str,
    played: &'static str,
    loader: &'static str,
    version: &'static str,
    tag: Option<(TagKind, &'static str)>,
}

const INSTANCES: [PreviewInstance; 3] = [
    PreviewInstance {
        name: "component-preview.instance-survival",
        played: "2h",
        loader: "Fabric",
        version: "1.21.6",
        tag: None,
    },
    PreviewInstance {
        name: "component-preview.instance-create",
        played: "214h",
        loader: "NeoForge",
        version: "1.21.1",
        tag: None,
    },
    PreviewInstance {
        name: "component-preview.instance-vanilla",
        played: "4.1h",
        loader: "Vanilla",
        version: "25w14a",
        tag: Some((TagKind::Snapshot, "component-preview.snapshot")),
    },
];

impl ComponentPreview {
    pub(super) fn render_lists(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        preview_group("component-preview.lists", cx).child(
            v_flex()
                .gap_4()
                .child(self.render_library(cx))
                .child(self.render_cards(cx))
                .child(self.render_content_list(window, cx))
                .child(
                    h_flex()
                        .items_start()
                        .gap_4()
                        .child(div().flex_1().min_w_0().child(self.render_resources(cx)))
                        .child(self.render_cart(window, cx)),
                ),
        )
    }

    fn render_library(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let rows = INSTANCES
            .iter()
            .enumerate()
            .map(|(index, instance)| self.instance_row(index, instance, cx).into_any_element());
        let toggle = list_group_toggle(
            "preview-group-toggle",
            tr(cx, "component-preview.modpacks"),
            INSTANCES.len(),
            self.lists.group_expanded,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.lists.group_expanded = !this.lists.group_expanded;
            cx.notify();
        }));
        let header = list_group_header("preview-group", toggle, cx).child(list_icon_button(
            "preview-group-more",
            ListRowKind::Instance,
            IconName::Ellipsis,
            tr(cx, "component-preview.context-menu"),
            cx,
        ));
        let mut rows: Vec<AnyElement> = rows.collect();
        let ungrouped = rows.pop();
        v_flex()
            .w_full()
            .overflow_hidden()
            .rounded_lg()
            .child(self.render_library_toolbar(cx))
            .child(header)
            .when(self.lists.group_expanded, |list| list.children(rows))
            .child(list_section_label(
                tr(cx, "component-preview.ungrouped"),
                cx,
            ))
            .children(ungrouped)
    }

    fn render_library_toolbar(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        toolbar_surface(cx)
            .child(
                h_flex()
                    .gap_2p5()
                    .child(search_input(&self.lists.library_search, false, false, cx).flex_1())
                    .child(
                        secondary_button("preview-new-group", false, cx)
                            .icon(DesignIcon::FolderPlus)
                            .label(tr(cx, "component-preview.new-group")),
                    )
                    .child(
                        primary_button("preview-create-instance", false, cx)
                            .icon(IconName::Plus)
                            .label(tr(cx, "component-preview.new-instance")),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        filter_button("preview-list-sort", IconName::ChevronDown, cx)
                            .label(tr(cx, "component-preview.last-played")),
                    )
                    .child(toolbar_divider(cx))
                    .child(
                        filter_button("preview-list-type", IconName::ChevronDown, cx)
                            .label(tr(cx, "component-preview.all")),
                    ),
            )
    }

    fn instance_row(
        &self,
        index: usize,
        instance: &PreviewInstance,
        cx: &Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let kind = ListRowKind::Instance;
        let selected = self.lists.selected_row == index;
        let game_version =
            list_game_version(instance.version, cx).children(instance.tag.map(
                |(tag_kind, label)| tag(("preview-row-tag", index), tag_kind, tr(cx, label), cx),
            ));
        list_row(("preview-instance-row", index), kind, index, selected, cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.lists.selected_row = index;
                cx.notify();
            }))
            .child(list_art(kind, cx).child(DesignIcon::Box))
            .child(
                list_primary(kind, list_title(kind, tr(cx, instance.name), false, cx)).child(
                    list_meta_line().child(list_meta(
                        Some(DesignIcon::Clock.into()),
                        instance.played,
                        cx,
                    )),
                ),
            )
            .child(list_loader(instance.loader, instance.loader, cx))
            .child(game_version)
            .child(
                list_actions(kind)
                    .child(list_icon_button(
                        ("preview-row-favorite", index),
                        kind,
                        IconName::Star,
                        tr(cx, "component-preview.favorites"),
                        cx,
                    ))
                    .child(
                        launch_button(("preview-row-launch", index), selected, true, false, cx)
                            .label(tr(cx, "instances.launch")),
                    ),
            )
    }
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/component_preview/lists.rs"]
mod tests;
