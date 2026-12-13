// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The layer strip above the map: mode switch, name toggle, icon toggles and the checklist.

use super::{Feature, Lab, Mode, features};
use crate::i18n::tr;
use axlauncher_core::desktop::seed_map::{Dimension, Layers, Marker};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, CheckboxState, Context, IconName, Label, ScrollableElement,
    SurfaceLevels, Window, div, h_flex, img, px, quiet_checkbox, quiet_tooltip, secondary_button,
    square_icon_button, v_flex,
};

/// The original icon toggle is 2.5rem wide; named toggles grow to 8rem.
const TOGGLE_SIDE: f32 = 40.;
const NAMED_TOGGLE: f32 = 128.;
const TOGGLE_ICON: f32 = 24.;
/// Layers whose markers are hidden at the current scale render at this opacity.
const HIDDEN_OPACITY: f32 = 0.68;
/// The checklist hangs over the map, which paints after the strip.
const CHECKLIST_LAYER: usize = 1;

impl Lab {
    fn layer_kinds(&self, cx: &axlauncher_ui::App) -> Vec<Feature> {
        let spawn = (self.dimension == Dimension::Overworld).then_some(Feature::Spawn);
        features::choices(self.dimension)
            .iter()
            .copied()
            .chain(spawn)
            .filter(|&kind| self.feature_supported(kind, cx))
            .collect()
    }

    fn toggle_layer(&mut self, kind: Feature, cx: &mut Context<'_, Self>) {
        self.layers.toggle(kind);
        self.generate(cx);
    }

    fn strip_heading(&self, cx: &Context<'_, Self>) -> AnyElement {
        let names_key = if self.chrome.names {
            "seed-map.hide-layer-names"
        } else {
            "seed-map.show-layer-names"
        };
        let names_icon = if self.chrome.names {
            IconName::EyeOff
        } else {
            IconName::Eye
        };
        let names = square_icon_button("map-names", names_icon, tr(cx, names_key), false, cx)
            .on_click(cx.listener(|this, _, _, cx| {
                this.chrome.names = !this.chrome.names;
                cx.notify();
            }));
        let expand_key = if self.chrome.layers_open {
            "seed-map.collapse-layers"
        } else {
            "seed-map.expand-layers"
        };
        let expand_icon = if self.chrome.layers_open {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        };
        let expand = square_icon_button(
            "map-expand-layers",
            expand_icon,
            tr(cx, expand_key),
            false,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.chrome.layers_open = !this.chrome.layers_open;
            cx.notify();
        }));
        h_flex()
            .gap_1()
            .pl_1()
            .flex_shrink_0()
            .child(
                Label::new(tr(cx, self.heading_key()))
                    .text_xs()
                    .font_weight(axlauncher_ui::FontWeight::EXTRA_BOLD)
                    .text_color(cx.theme().muted_foreground)
                    .mr_1(),
            )
            .child(self.mode_switch(cx))
            .child(names)
            .child(expand)
            .into_any_element()
    }

    fn layer_toggle(&self, kind: Feature, cx: &Context<'_, Self>) -> AnyElement {
        let selected = self.layers.contains(kind);
        let hidden = self.camera.level() > kind.max_scale();
        let surfaces = SurfaceLevels::current(cx);
        let icon = self.icons.get(Marker {
            kind,
            at: [0, 0],
            ship: None,
        });
        let named = self.chrome.names;
        div()
            .id(("map-layer", kind as usize))
            .h(px(TOGGLE_SIDE))
            .when(named, |b| {
                b.min_w(px(NAMED_TOGGLE)).px(px(10.)).justify_start()
            })
            .when(!named, |b| b.w(px(TOGGLE_SIDE)).justify_center())
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .border_1()
            .when(selected, |b| {
                b.bg(cx.theme().primary.opacity(0.85))
                    .border_color(cx.theme().primary)
            })
            .when(!selected, |b| {
                b.bg(surfaces.overlay)
                    .border_color(surfaces.border)
                    .hover(|b| b.bg(surfaces.raised))
            })
            .when(hidden, |b| b.opacity(HIDDEN_OPACITY))
            .tooltip({
                let text = layer_tooltip(kind, self.camera.level(), cx);
                move |window, cx| quiet_tooltip(text.clone(), window, cx)
            })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_layer(kind, cx)))
            .when_some(icon, |b, icon| {
                b.child(img(icon).size(px(TOGGLE_ICON)).flex_shrink_0())
            })
            .when(named, |b| {
                b.child(Label::new(features::label(kind, cx)).text_xs().truncate())
            })
            .into_any_element()
    }

    pub(super) fn layer_strip(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let mut options = h_flex()
            .id("map-layer-options")
            .min_w_0()
            .flex_1()
            .gap(px(6.))
            .p(px(2.))
            .overflow_x_scrollbar();
        let toggles = match self.mode {
            Mode::Structures => self
                .layer_kinds(cx)
                .into_iter()
                .map(|kind| self.layer_toggle(kind, cx))
                .collect(),
            Mode::Ores => self.ore_options(cx),
            Mode::Underground => Vec::new(),
        };
        options = options.children(toggles);
        div()
            .relative()
            .flex_shrink_0()
            .child(
                h_flex()
                    .min_h(px(64.))
                    .gap_2()
                    .px(px(10.))
                    .py(px(7.))
                    .rounded_t_md()
                    .border_1()
                    .border_color(surfaces.border)
                    .bg(surfaces.raised)
                    .child(self.strip_heading(cx))
                    .child(options),
            )
            .when(
                self.chrome.layers_open && self.mode != Mode::Underground,
                |strip| {
                    strip.child(
                        axlauncher_ui::deferred(self.layer_checklist(window, cx))
                            .with_priority(CHECKLIST_LAYER),
                    )
                },
            )
            .into_any_element()
    }

    /// Ore toggles, the End notice and the spawn toggle, as the original ore strip.
    fn ore_options(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let ores = self.available_ores(cx);
        let mut options = Vec::new();
        if ores.is_empty() {
            options.push(
                Label::new(tr(cx, "seed-map.no-ores-in-end"))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .into_any_element(),
            );
        }
        options.extend(ores.into_iter().map(|kind| self.ore_toggle(kind, cx)));
        if self.dimension == Dimension::Overworld {
            options.push(self.layer_toggle(Feature::Spawn, cx));
        }
        options
    }

    fn bulk(&mut self, layers: Layers, cx: &mut Context<'_, Self>) {
        self.layers = layers;
        self.generate(cx);
    }

    fn structure_actions(&self, cx: &Context<'_, Self>) -> [AnyElement; 3] {
        let kinds = self.layer_kinds(cx);
        let (mut all, mut none) = (self.layers, self.layers);
        for &kind in &kinds {
            all.set(kind, true);
            none.set(kind, false);
        }
        [
            secondary_button("map-layers-all", false, cx)
                .label(tr(cx, "seed-map.select-all"))
                .on_click(cx.listener(move |this, _, _, cx| this.bulk(all, cx)))
                .into_any_element(),
            secondary_button("map-layers-none", false, cx)
                .label(tr(cx, "seed-map.clear"))
                .on_click(cx.listener(move |this, _, _, cx| this.bulk(none, cx)))
                .into_any_element(),
            secondary_button("map-layers-reset", false, cx)
                .label(tr(cx, "seed-map.reset"))
                .on_click(cx.listener(|this, _, _, cx| this.bulk(features::default_layers(), cx)))
                .into_any_element(),
        ]
    }

    fn ore_actions(&self, cx: &Context<'_, Self>) -> [AnyElement; 3] {
        let keys = ["seed-map.select-all", "seed-map.clear", "seed-map.reset"];
        let mut index = 0_u8;
        keys.map(|key| {
            let action = index;
            index += 1;
            secondary_button(("map-ores-bulk", usize::from(action)), false, cx)
                .label(tr(cx, key))
                .on_click(cx.listener(move |this, _, _, cx| this.bulk_ores(action, cx)))
                .into_any_element()
        })
    }

    fn checklist_rows(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Vec<AnyElement> {
        if self.mode == Mode::Structures {
            let kinds = self.layer_kinds(cx);
            return kinds
                .into_iter()
                .map(|kind| self.checklist_row(kind, window, cx))
                .collect();
        }
        let mut rows = self
            .available_ores(cx)
            .into_iter()
            .map(|kind| self.ore_check_row(kind, window, cx))
            .collect::<Vec<_>>();
        if self.dimension == Dimension::Overworld {
            rows.push(self.checklist_row(Feature::Spawn, window, cx));
        }
        rows
    }

    fn layer_checklist(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let actions = if self.mode == Mode::Structures {
            self.structure_actions(cx)
        } else {
            self.ore_actions(cx)
        };
        let grid = div()
            .id("map-layer-checklist")
            .grid()
            .grid_cols(4)
            .gap_x_3()
            .gap_y_1()
            .p(px(10.))
            .rounded_sm()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.card)
            .overflow_y_scrollbar()
            .children(self.checklist_rows(window, cx));
        let range = (self.mode == Mode::Ores && !self.available_ores(cx).is_empty())
            .then(|| self.ore_range(cx))
            .flatten();
        v_flex()
            .id("map-layer-panel")
            .absolute()
            .top(px(70.))
            .left(px(-1.))
            .right(px(-1.))
            .max_h(px(416.))
            .gap_2()
            .p(px(10.))
            .rounded_md()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.raised)
            .shadow(surfaces.float_shadow(cx))
            .occlude()
            .child(h_flex().gap_1().children(actions))
            .child(grid)
            .children(range)
            .into_any_element()
    }

    fn checklist_row(
        &self,
        kind: Feature,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let state = if self.layers.contains(kind) {
            CheckboxState::Checked
        } else {
            CheckboxState::Unchecked
        };
        let disabled = self.camera.level() > kind.max_scale();
        let toggle = cx.listener(move |this, _: &(), _, cx| this.toggle_layer(kind, cx));
        let icon = self.icons.get(Marker {
            kind,
            at: [0, 0],
            ship: None,
        });
        h_flex()
            .id(("map-check-row", kind as usize))
            .gap_2()
            .p(px(5.))
            .rounded_sm()
            .min_w_0()
            .when_some(icon, |row, icon| {
                row.child(img(icon).size(px(22.)).flex_shrink_0())
            })
            .child(
                quiet_checkbox(
                    ("map-check", kind as usize),
                    features::label(kind, cx),
                    state,
                    disabled,
                    window,
                    cx,
                )
                .on_change(move |_, _, window, cx| toggle(&(), window, cx)),
            )
            .into_any_element()
    }
}

fn layer_tooltip(kind: Feature, level: i32, cx: &axlauncher_ui::App) -> String {
    let name = features::label(kind, cx);
    if level > kind.max_scale() {
        return tr(cx, "seed-map.zoom-to-show").replace("{layer}", name);
    }
    name.to_owned()
}
