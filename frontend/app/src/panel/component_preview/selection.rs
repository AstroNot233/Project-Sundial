// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    CheckboxState, Context, Disableable, IconName, IntoElement, QuietSwitch, QuietTabs, Window,
    active_select, compact_select, div, filter_button, h_flex, quiet_checkbox, rems, search_input,
    v_flex,
};

use crate::i18n::tr;

use super::ComponentPreview;

impl ComponentPreview {
    pub(super) fn render_fields(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        v_flex()
            .w_full()
            .max_w(rems(36.))
            .gap_3()
            .child(
                search_input(&self.input, false, false, cx)
                    .id("preview-input")
                    .aria_label(tr(cx, "component-preview.input-label"))
                    .w_full(),
            )
            .child(
                search_input(&self.compact_input, true, false, cx)
                    .id("preview-search-compact")
                    .aria_label(tr(cx, "component-preview.compact-search"))
                    .w_64()
                    .max_w_full(),
            )
            .child(self.render_selects_and_filters(cx))
    }

    fn render_selects_and_filters(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let sort_icon = if self.descending_sort {
            IconName::ArrowDown
        } else {
            IconName::ArrowUp
        };
        let sort_label = if self.descending_sort {
            tr(cx, "component-preview.sort")
        } else {
            tr(cx, "component-preview.ascending")
        };
        h_flex()
            .w_full()
            .flex_wrap()
            .gap_3()
            .child(
                div().w(rems(11.)).h_8().max_w_full().child(
                    compact_select(&self.select, false, cx)
                        .id("preview-select")
                        .accessibility_label(tr(cx, "component-preview.select"))
                        .title_prefix(tr(cx, "component-preview.loader")),
                ),
            )
            .child(
                div().w_40().h_8().max_w_full().child(
                    active_select(&self.active_select, false, cx)
                        .id("preview-select-active")
                        .accessibility_label(tr(cx, "component-preview.active-select")),
                ),
            )
            .child(
                div().w_40().h_8().max_w_full().child(
                    compact_select(&self.disabled_select, true, cx)
                        .id("preview-select-disabled")
                        .accessibility_label(tr(cx, "component-preview.disabled-select")),
                ),
            )
            .child(self.render_sort_dropdown("preview-sort", sort_icon, sort_label, false, cx))
            .child(
                self.render_filter_dropdown(
                    filter_button("preview-filter", IconName::Settings2, cx)
                        .label(tr(cx, "component-preview.filter")),
                    cx,
                ),
            )
    }

    pub(super) fn render_switches(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let checks = [
            ("preview-unchecked", "component-preview.unchecked"),
            ("preview-checked", "component-preview.checked"),
            ("preview-mixed", "component-preview.mixed"),
        ];
        let checkboxes = checks
            .into_iter()
            .zip(self.checkboxes)
            .enumerate()
            .map(|(index, ((id, label), state))| {
                Self::checkbox_example(index, id, label, state, window, cx)
            })
            .collect::<Vec<_>>();
        h_flex()
            .flex_wrap()
            .gap_4()
            .children(checkboxes)
            .child(
                QuietSwitch::new(
                    "preview-switch",
                    tr(cx, "component-preview.switch"),
                    self.switch_on,
                )
                .on_change(cx.listener(|this, checked, _, cx| {
                    this.switch_on = *checked;
                    cx.notify();
                })),
            )
            .child(
                QuietSwitch::new(
                    "preview-switch-disabled",
                    tr(cx, "component-preview.disabled"),
                    false,
                )
                .disabled(true),
            )
    }

    fn checkbox_example(
        index: usize,
        id: &'static str,
        label: &'static str,
        state: CheckboxState,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let change = cx.listener(move |this, next: &CheckboxState, _, cx| {
            this.update_checkbox(index, *next, cx)
        });
        quiet_checkbox(id, tr(cx, label), state, false, window, cx)
            .on_change(move |next, _, window, cx| change(&next, window, cx))
    }

    fn update_checkbox(&mut self, index: usize, next: CheckboxState, cx: &mut Context<'_, Self>) {
        if let Some(value) = self.checkboxes.get_mut(index) {
            *value = next;
            cx.notify();
        }
    }

    pub(super) fn render_segments(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let choices = [
            (IconName::FileText, "component-preview.details"),
            (IconName::LayoutDashboard, "component-preview.grid"),
            (IconName::GalleryVerticalEnd, "component-preview.gallery"),
        ];
        choices
            .into_iter()
            .fold(
                QuietTabs::segmented("preview-segments"),
                |tabs, (icon, key)| tabs.tab(Some(icon.into()), tr(cx, key)),
            )
            .selected_index(self.segment)
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.segment = *index;
                cx.notify();
            }))
    }
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/component_preview/selection.rs"]
mod tests;
