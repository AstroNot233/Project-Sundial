// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::kit::assets::IconName;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, App, Button, Context, Entity, GroupBox, IndexPath, InputState, IntoElement, Label,
    Render, SelectState, Switch, Window, compact_secondary_button, compact_select, folder_tab,
    folder_tabs, h_flex, outlined_button, prepend_icon_button, primary_button, rems,
    secondary_button, square_icon_button, text_input, tonal_button, v_flex,
};

use crate::i18n::tr;

const CHOICES: [&str; 3] = ["Vanilla", "Fabric", "NeoForge"];

pub(super) struct ComponentPreview {
    input: Entity<InputState>,
    select: Entity<SelectState<Vec<&'static str>>>,
    disabled_select: Entity<SelectState<Vec<&'static str>>>,
    selected_tab: usize,
    selected_icon: IconName,
    switch_on: bool,
}

impl ComponentPreview {
    pub(super) fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        Self {
            input: cx.new(|cx| {
                InputState::new(window, cx).placeholder(tr(cx, "component-preview.input"))
            }),
            select: cx
                .new(|cx| SelectState::new(CHOICES.to_vec(), Some(IndexPath::new(1)), window, cx)),
            disabled_select: cx
                .new(|cx| SelectState::new(CHOICES.to_vec(), Some(IndexPath::new(1)), window, cx)),
            selected_tab: 0,
            selected_icon: IconName::Star,
            switch_on: true,
        }
    }
}

impl Render for ComponentPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
            .id("component-preview")
            .flex_shrink_0()
            .gap_4()
            .child(
                GroupBox::new()
                    .id("preview-buttons")
                    .title(
                        Label::new(tr(cx, "component-preview.buttons"))
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        v_flex()
                            .gap_3()
                            .child(self.render_buttons(cx))
                            .child(self.render_icon_buttons(cx)),
                    ),
            )
            .child(self.render_fields(cx))
            .child(self.render_tabs(cx))
            .child(
                Switch::new("component-preview-switch")
                    .checked(self.switch_on)
                    .label(tr(cx, "component-preview.switch"))
                    .on_change(cx.listener(|this, checked, _, cx| {
                        this.switch_on = *checked;
                        cx.notify();
                    })),
            )
    }
}

impl ComponentPreview {
    fn render_buttons(&self, cx: &App) -> impl IntoElement + use<> {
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
                compact_secondary_button("preview-compact", false, cx)
                    .label(tr(cx, "component-preview.compact")),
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
    }

    fn render_icon_buttons(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let examples = [
            (
                "preview-favorites",
                IconName::Star,
                "component-preview.favorites",
            ),
            (
                "preview-dashboard",
                IconName::LayoutDashboard,
                "component-preview.dashboard",
            ),
            ("preview-news", IconName::FileText, "component-preview.news"),
        ];
        h_flex().gap_1().children(
            examples
                .into_iter()
                .map(|(id, icon, label)| self.render_icon_button(id, icon, tr(cx, label), cx)),
        )
    }

    fn render_icon_button(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        cx: &Context<'_, Self>,
    ) -> Button {
        square_icon_button(id, icon, label, self.selected_icon == icon, cx).on_click(cx.listener(
            move |this, _, _, cx| {
                this.selected_icon = icon;
                cx.notify();
            },
        ))
    }

    fn render_fields(&self, cx: &App) -> impl IntoElement + use<> {
        v_flex()
            .w_full()
            .max_w(rems(36.))
            .gap_3()
            .child(
                text_input(&self.input, false, cx)
                    .id("preview-input")
                    .aria_label(tr(cx, "component-preview.input-label"))
                    .w_full(),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .child(
                        compact_select(&self.select, false, cx)
                            .id("preview-select")
                            .accessibility_label(tr(cx, "component-preview.select"))
                            .w_40(),
                    )
                    .child(
                        compact_select(&self.disabled_select, true, cx)
                            .id("preview-select-disabled")
                            .accessibility_label(tr(cx, "component-preview.disabled-select"))
                            .w_40(),
                    ),
            )
    }

    fn render_tabs(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let labels = [
            tr(cx, "component-preview.description"),
            tr(cx, "component-preview.versions"),
        ];
        folder_tabs("preview-tabs", cx)
            .children(labels.into_iter().enumerate().map(|(index, label)| {
                folder_tab(label).debug_selector(move || format!("preview-tab-{index}"))
            }))
            .selected_index(self.selected_tab)
            .on_click(cx.listener(|this, index, _, cx| {
                this.selected_tab = *index;
                cx.notify();
            }))
    }
}
