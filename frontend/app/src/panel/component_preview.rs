// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

mod home;
mod interaction;
mod lists;
mod menus;
mod selection;

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/panel/component_preview.rs"]
mod tests;

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, App, Button, CheckboxState, Context, ElementId, Entity, GroupBox, IconName,
    IndexPath, InputState, IntoElement, Label, QuietTabs, Render, SelectState, TagKind, Window,
    add_button, category_chip, edge_tabs, filled_icon_button, glass_button, h_flex, launch_button,
    navigation_tile, outlined_button, play_button, prepend_icon_button, primary_button,
    secondary_button, square_icon_button, tag, tonal_button, v_flex,
};

use crate::i18n::tr;

const CHOICES: [&str; 3] = ["Vanilla", "Fabric", "NeoForge"];
const DESTINATIONS: [(IconName, &str); 3] = [
    (IconName::Star, "component-preview.favorites"),
    (IconName::LayoutDashboard, "component-preview.dashboard"),
    (IconName::FileText, "component-preview.news"),
];

pub(super) struct ComponentPreview {
    input: Entity<InputState>,
    compact_input: Entity<InputState>,
    select: Entity<SelectState<Vec<&'static str>>>,
    active_select: Entity<SelectState<Vec<&'static str>>>,
    disabled_select: Entity<SelectState<Vec<&'static str>>>,
    selected_tab: usize,
    selected_destination: usize,
    segment: usize,
    category: usize,
    checkboxes: [CheckboxState; 3],
    added: bool,
    primary_added: bool,
    switch_on: bool,
    filter_categories: [bool; 5],
    selected_instance: usize,
    sort_field: usize,
    descending_sort: bool,
    lists: lists::ListPreview,
}

impl ComponentPreview {
    pub(super) fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        Self {
            input: preview_input("component-preview.input", window, cx),
            compact_input: preview_input("component-preview.compact-search", window, cx),
            select: cx
                .new(|cx| SelectState::new(CHOICES.to_vec(), Some(IndexPath::new(1)), window, cx)),
            active_select: cx
                .new(|cx| SelectState::new(CHOICES.to_vec(), Some(IndexPath::new(2)), window, cx)),
            disabled_select: cx
                .new(|cx| SelectState::new(CHOICES.to_vec(), Some(IndexPath::new(1)), window, cx)),
            selected_tab: 0,
            selected_destination: 0,
            segment: 0,
            category: 0,
            checkboxes: [
                CheckboxState::Unchecked,
                CheckboxState::Checked,
                CheckboxState::Indeterminate,
            ],
            added: false,
            primary_added: false,
            switch_on: true,
            filter_categories: [true, false, true, false, false],
            selected_instance: 0,
            sort_field: 0,
            descending_sort: true,
            lists: lists::ListPreview::new(window, cx),
        }
    }
}

fn preview_input(key: &'static str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(tr(cx, key)))
}

impl Render for ComponentPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
            .id("component-preview")
            .flex_shrink_0()
            .gap_4()
            .child(
                preview_group("component-preview.buttons", cx).child(
                    v_flex()
                        .gap_3()
                        .child(self.render_buttons(cx))
                        .child(self.render_icon_buttons(cx)),
                ),
            )
            .child(
                preview_group("component-preview.inputs", cx).child(
                    v_flex()
                        .gap_3()
                        .child(self.render_fields(cx))
                        .child(self.render_switches(window, cx))
                        .child(self.render_segments(cx)),
                ),
            )
            .child(preview_group("component-preview.tags", cx).child(self.render_tags(cx)))
            .child(
                preview_group("component-preview.navigation", cx).child(
                    v_flex()
                        .gap_3()
                        .child(self.render_navigation(cx))
                        .child(self.render_tabs(cx)),
                ),
            )
            .child(self.render_lists(window, cx))
            .child(home::render_home(cx))
            .child(self.render_interactions(cx))
    }
}

impl ComponentPreview {
    fn render_buttons(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        v_flex()
            .gap_3()
            .child(self.render_standard_buttons(cx))
            .child(self.render_launch_buttons(cx))
    }

    fn render_standard_buttons(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        h_flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                primary_button("preview-primary", false, cx)
                    .label(tr(cx, "component-preview.primary")),
            )
            .child(
                secondary_button("preview-secondary", false, cx)
                    .label(tr(cx, "component-preview.secondary")),
            )
            .child(
                primary_button("preview-disabled", true, cx)
                    .label(tr(cx, "component-preview.disabled")),
            )
            .child(
                prepend_icon_button("preview-leading-icon", IconName::Plus, false, cx)
                    .label(tr(cx, "component-preview.leading-icon")),
            )
            .child(
                tonal_button("preview-tonal", false, cx).label(tr(cx, "component-preview.tonal")),
            )
            .child(
                outlined_button("preview-outlined", false, cx)
                    .label(tr(cx, "component-preview.outlined")),
            )
            .child(
                self.render_instance_picker(
                    glass_button("preview-glass", cx)
                        .icon(IconName::ChevronsUpDown)
                        .label(tr(cx, "component-preview.glass")),
                    cx,
                ),
            )
    }

    fn render_launch_buttons(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let launch = tr(cx, "instances.launch");
        h_flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(launch_button("preview-launch", false, false, false, cx).label(launch))
            .child(launch_button("preview-launch-primary", true, false, false, cx).label(launch))
            .child(launch_button("preview-launch-small", false, true, false, cx).label(launch))
            .child(
                launch_button("preview-launch-small-primary", true, true, false, cx).label(launch),
            )
            .child(
                add_button("preview-add", false, self.added, cx)
                    .label(add_label(self.added, cx))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.added = true;
                        cx.notify();
                    })),
            )
            .child(
                add_button("preview-add-primary", true, self.primary_added, cx)
                    .label(add_label(self.primary_added, cx))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.primary_added = true;
                        cx.notify();
                    })),
            )
            .child(play_button("preview-play", false, cx).label(tr(cx, "component-preview.play")))
    }

    fn render_icon_buttons(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        h_flex()
            .gap_1()
            .children(
                DESTINATIONS
                    .into_iter()
                    .enumerate()
                    .map(|(index, (icon, label))| {
                        self.render_icon_button(
                            ("preview-icon", index).into(),
                            index,
                            icon,
                            tr(cx, label),
                            cx,
                        )
                    }),
            )
            .child(filled_icon_button(
                "preview-filled",
                IconName::Star,
                tr(cx, "component-preview.favorites"),
                false,
                cx,
            ))
            .child(filled_icon_button(
                "preview-small-icon",
                IconName::FileText,
                tr(cx, "component-preview.news"),
                true,
                cx,
            ))
    }

    fn render_icon_button(
        &self,
        id: ElementId,
        index: usize,
        icon: IconName,
        label: &'static str,
        cx: &Context<'_, Self>,
    ) -> Button {
        square_icon_button(id, icon, label, self.selected_destination == index, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.select_destination(index, cx)))
    }

    fn render_tags(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let categories = [
            ("preview-all", "component-preview.all", 12, false),
            ("preview-projects", "component-preview.mods", 10, false),
            (
                "preview-duplicates",
                "component-preview.duplicates",
                2,
                true,
            ),
        ];
        v_flex().gap_3().child(render_badges(cx)).child(
            h_flex()
                .flex_wrap()
                .gap_2()
                .children(categories.into_iter().enumerate().map(
                    |(index, (id, label, count, warning))| {
                        category_chip(
                            id,
                            tr(cx, label),
                            count,
                            self.category == index,
                            warning,
                            cx,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.select_category(index, cx)),
                        )
                    },
                )),
        )
    }

    fn render_navigation(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        h_flex()
            .items_start()
            .gap_3()
            .child(
                edge_tabs(cx).children(DESTINATIONS.into_iter().enumerate().map(
                    |(index, (icon, label))| {
                        self.render_icon_button(
                            ("preview-edge", index).into(),
                            index,
                            icon,
                            tr(cx, label),
                            cx,
                        )
                    },
                )),
            )
            .children(
                DESTINATIONS
                    .into_iter()
                    .enumerate()
                    .map(|(index, (icon, label))| {
                        navigation_tile(
                            ("preview-nav", index),
                            icon,
                            tr(cx, label),
                            self.selected_destination == index,
                            cx,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.select_destination(index, cx)),
                        )
                    }),
            )
    }

    fn select_category(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.category = index;
        cx.notify();
    }

    fn select_destination(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.selected_destination = index;
        cx.notify();
    }

    fn render_tabs(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let labels = [
            tr(cx, "component-preview.description"),
            tr(cx, "component-preview.versions"),
        ];
        labels
            .into_iter()
            .fold(QuietTabs::folder("preview-tabs"), |tabs, label| {
                tabs.counted_tab(Some(IconName::FileText.into()), label, "2")
            })
            .selected_index(self.selected_tab)
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.selected_tab = *index;
                cx.notify();
            }))
    }
}

fn preview_group(key: &'static str, cx: &App) -> GroupBox {
    GroupBox::new().id(key).title(
        Label::new(tr(cx, key))
            .text_sm()
            .text_color(cx.theme().muted_foreground),
    )
}

fn add_label(added: bool, cx: &App) -> &'static str {
    tr(
        cx,
        if added {
            "component-preview.added"
        } else {
            "component-preview.add"
        },
    )
}

fn render_badges(cx: &App) -> impl IntoElement + use<> {
    let badges = [
        (
            "preview-optimization",
            TagKind::Primary,
            tr(cx, "component-preview.optimization"),
        ),
        (
            "preview-client",
            TagKind::Neutral,
            tr(cx, "component-preview.client"),
        ),
        ("preview-source", TagKind::Source, "Modrinth"),
        (
            "preview-snapshot",
            TagKind::Snapshot,
            tr(cx, "component-preview.snapshot"),
        ),
        (
            "preview-april-fools",
            TagKind::AprilFools,
            tr(cx, "component-preview.april-fools"),
        ),
        ("preview-count", TagKind::Count, "2"),
    ];
    h_flex().flex_wrap().gap_2().children(
        badges
            .into_iter()
            .map(|(id, kind, title)| tag(id, kind, title, cx)),
    )
}
