// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The inspector frame: header, tabs and the tab content each tab shows.

use super::{Inspector, Tab};
use crate::{i18n::tr, panel::lab::features};
use axlauncher_core::desktop::seed_map::Layout;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, Context, IconName, IntoElement, Label, QuietTabs, Render,
    ScrollableElement, Window, div, h_flex, square_icon_button, v_flex,
};

impl Inspector {
    fn header(&self, cx: &Context<'_, Self>) -> AnyElement {
        let title = features::marker_title(self.marker, cx);
        let [x, z] = self.marker.at;
        let version = self.inputs.version;
        let close = square_icon_button(
            "close-structure",
            IconName::Close,
            tr(cx, "seed-map.details.close"),
            false,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| this.close(cx)));
        h_flex()
            .flex_shrink_0()
            .justify_between()
            .gap_3()
            .pb_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        Label::new(title)
                            .font_weight(axlauncher_ui::FontWeight::BOLD)
                            .truncate(),
                    )
                    .child(
                        Label::new(format!("{version} · {x}, {z}"))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                    ),
            )
            .child(close)
            .into_any_element()
    }

    fn tabs(&self, cx: &Context<'_, Self>) -> AnyElement {
        let index = match self.tab {
            Tab::Overview => 0,
            Tab::Layout => 1,
            Tab::Loot => 2,
        };
        QuietTabs::segmented("structure-tabs")
            .tab(None, tr(cx, "seed-map.details.overview"))
            .tab(None, tr(cx, "seed-map.details.layout"))
            .tab(None, tr(cx, "seed-map.details.loot"))
            .selected_index(index)
            .on_change(cx.listener(|this, index, _, cx| {
                let tab = match *index {
                    0 => Tab::Overview,
                    1 => Tab::Layout,
                    _ => Tab::Loot,
                };
                this.set_tab(tab, cx);
            }))
            .into_any_element()
    }

    fn unsupported(&self, cx: &Context<'_, Self>) -> AnyElement {
        div()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(tr(cx, "seed-map.details.unsupported"))
            .into_any_element()
    }

    /// Overview and loot scroll as one column; the layout tab pins its preview.
    fn content(
        &self,
        layout: &Layout,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let actions = self.actions(window, cx);
        if !layout.insight.supported {
            return v_flex()
                .gap_3()
                .child(actions)
                .child(self.unsupported(cx))
                .into_any_element();
        }
        let column = v_flex().flex_1().min_h_0().gap_3().child(self.tabs(cx));
        if self.tab == Tab::Layout {
            return column
                .child(actions)
                .child(self.body(layout, cx))
                .into_any_element();
        }
        let tab = match self.tab {
            Tab::Loot => self.loot_tab(cx),
            _ => self.overview(&layout.insight, cx),
        };
        column
            .child(
                v_flex()
                    .id("structure-scroll")
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .overflow_y_scrollbar()
                    .child(actions)
                    .child(self.capabilities(layout, cx))
                    .child(tab)
                    .child(self.footer(&layout.insight, cx)),
            )
            .into_any_element()
    }
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if self.layout.is_some() {
            self.sync_loot_select(window, cx);
        }
        let mut panel = v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .border_l_1()
            .border_color(cx.theme().border)
            .p_3()
            .gap_3()
            .child(self.header(cx));
        if let Some(layout) = self.layout.clone() {
            panel = panel.child(self.content(&layout, window, cx));
        } else if let Some(error) = &self.error {
            panel = panel
                .child(Label::new(tr(cx, "seed-map.details.failed")).text_sm())
                .child(
                    Label::new(error.clone())
                        .text_xs()
                        .text_color(cx.theme().muted_foreground),
                );
        } else {
            panel = panel.child(Label::new(tr(cx, "seed-map.details.loading")).text_sm());
        }
        panel
    }
}
