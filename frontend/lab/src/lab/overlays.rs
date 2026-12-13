// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Controls floating over the map: zoom and tool stacks, status chips, settings and the bottom bar.

use super::{
    Lab,
    camera::{MAX_SCALE, MIN_SCALE},
};
use crate::i18n::tr;
mod status;
use axlauncher_core::desktop::seed_map::Dimension;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, Button, Context, DesignIcon, Disableable, Div, IconName, Label,
    QuietSwitch, SurfaceLevels, Window, div, h_flex, px, secondary_button, square_icon_button,
    tonal_button,
};

/// Stacks start below the coordinate ruler, matching the original 2.5rem inset.
const STACK_TOP: f32 = 40.;
const EDGE: f32 = 12.;
/// Bottom-bar actions share one width so the bar reads as a single toolbar.
const ACTION_WIDTH: f32 = 116.;

fn floating(cx: &axlauncher_ui::App) -> Div {
    let surfaces = SurfaceLevels::current(cx);
    div()
        .absolute()
        .border_1()
        .border_color(surfaces.border)
        .rounded_md()
        .bg(surfaces.raised)
        .shadow(surfaces.float_shadow(cx))
        .occlude()
}

/// Centers a status chip horizontally at the top of the map, like `translateX(-50%)`.
pub(super) fn top_center(chip: Div) -> AnyElement {
    div()
        .absolute()
        .top(px(EDGE))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(chip.relative())
        .into_any_element()
}

impl Lab {
    pub(super) fn zoom_stack(&self, cx: &Context<'_, Self>) -> AnyElement {
        let zoom = |id, icon, key, factor: f64, disabled: bool, cx: &Context<'_, Self>| {
            square_icon_button(id, icon, tr(cx, key), false, cx)
                .disabled(disabled)
                .on_click(cx.listener(move |this, _, w, cx| this.zoom_center(factor, w, cx)))
        };
        let spawn = square_icon_button(
            "map-center-spawn",
            DesignIcon::Compass,
            tr(cx, "seed-map.center-spawn"),
            false,
            cx,
        )
        .disabled(self.spawn.is_none() || self.dimension != Dimension::Overworld)
        .on_click(cx.listener(|this, _, window, cx| this.center_spawn(window, cx)));
        floating(cx)
            .top(px(STACK_TOP))
            .left(px(EDGE))
            .p(px(5.))
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(zoom(
                "map-zoom-in",
                IconName::Plus,
                "seed-map.zoom-in",
                2.,
                self.camera.scale <= MIN_SCALE,
                cx,
            ))
            .child(zoom(
                "map-zoom-out",
                IconName::Minus,
                "seed-map.zoom-out",
                0.5,
                self.camera.scale >= MAX_SCALE,
                cx,
            ))
            .child(spawn)
            .into_any_element()
    }

    pub(super) fn tool_stack(&self, cx: &Context<'_, Self>) -> AnyElement {
        let chrome = &self.chrome;
        let (full_icon, full_key) = if chrome.expanded {
            (DesignIcon::Shrink, "seed-map.exit-fullscreen")
        } else {
            (DesignIcon::Expand, "seed-map.fullscreen")
        };
        let fullscreen =
            square_icon_button("map-fullscreen", full_icon, tr(cx, full_key), false, cx).on_click(
                cx.listener(|this, _, _, cx| {
                    this.chrome.expanded = !this.chrome.expanded;
                    cx.notify();
                }),
            );
        let ruler = square_icon_button(
            "map-ruler",
            DesignIcon::Scale,
            tr(cx, "seed-map.ruler"),
            chrome.measuring,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.chrome.measuring = !this.chrome.measuring;
            cx.notify();
        }));
        let settings = square_icon_button(
            "map-settings",
            IconName::Settings,
            tr(cx, "seed-map.settings"),
            chrome.settings_open,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.chrome.settings_open = !this.chrome.settings_open;
            cx.notify();
        }));
        floating(cx)
            .top(px(STACK_TOP))
            .right(px(EDGE))
            .p(px(5.))
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(fullscreen)
            .child(ruler)
            .child(settings)
            .into_any_element()
    }

    fn zoom_center(&mut self, factor: f64, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.zoom(self.camera.bounds.center(), factor, window, cx);
    }

    fn clear_ruler(&mut self, cx: &mut Context<'_, Self>) {
        self.ruler.clear();
        cx.notify();
    }

    pub(super) fn chip(&self, cx: &Context<'_, Self>) -> Div {
        floating(cx)
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(9.))
            .py(px(5.))
            .text_xs()
            .font_weight(axlauncher_ui::FontWeight::BOLD)
            .text_color(cx.theme().muted_foreground)
    }

    pub(super) fn status_chips(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let mut chips = Vec::new();
        let ore_status = self.ore_status(cx);
        let ore_mode = ore_status.is_some();
        chips.extend(ore_status);
        if self.tiles.loading() && !ore_mode {
            chips.push(top_center(
                self.chip(cx)
                    .child(axlauncher_ui::Icon::new(IconName::RefreshCw).size_3())
                    .child(tr(cx, "seed-map.loading")),
            ));
        }
        if let [a, b] = self.ruler.as_slice() {
            let distance = f64::from(b[0] - a[0]).hypot(f64::from(b[1] - a[1])).round();
            let clear = square_icon_button(
                "map-clear-ruler",
                IconName::Close,
                tr(cx, "seed-map.clear-ruler"),
                false,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| this.clear_ruler(cx)));
            chips.push(
                self.chip(cx)
                    .bottom(px(84.))
                    .left(px(EDGE))
                    .child(axlauncher_ui::Icon::new(DesignIcon::Scale).size_3())
                    .child(tr(cx, "seed-map.distance").replace("{distance}", &distance.to_string()))
                    .child(clear)
                    .into_any_element(),
            );
        }
        chips
    }

    fn setting_row(
        &self,
        label: &'static str,
        id: &'static str,
        on: bool,
        disabled: bool,
        cx: &Context<'_, Self>,
        set: fn(&mut Self, bool),
    ) -> AnyElement {
        h_flex()
            .mt_3()
            .justify_between()
            .gap_4()
            .text_sm()
            .child(Label::new(tr(cx, label)).id(label))
            .child(
                QuietSwitch::new(id, tr(cx, label), on)
                    .hide_label()
                    .disabled(disabled)
                    .on_change(cx.listener(move |this, enabled, _, cx| {
                        set(this, *enabled);
                        this.generate(cx);
                    })),
            )
            .into_any_element()
    }

    pub(super) fn settings_panel(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        if !self.chrome.settings_open {
            return None;
        }
        let surfaces = SurfaceLevels::current(cx);
        let close = square_icon_button(
            "map-settings-close",
            IconName::Close,
            tr(cx, "seed-map.close-panel"),
            false,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.chrome.settings_open = false;
            cx.notify();
        }));
        let panel = floating(cx)
            .id("map-settings-panel")
            .right(px(EDGE))
            .bottom(px(69.))
            .w(px(272.))
            .max_h(px(448.))
            .p_3()
            .overflow_y_scroll()
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        Label::new(tr(cx, "seed-map.settings"))
                            .text_sm()
                            .font_weight(axlauncher_ui::FontWeight::BOLD),
                    )
                    .child(close),
            )
            .child(self.setting_row(
                "seed-map.chunk-coordinates",
                "map-chunk-grid",
                self.chrome.chunk_grid,
                false,
                cx,
                |this, on| this.chrome.chunk_grid = on,
            ))
            .child(self.setting_row(
                "seed-map.contours",
                "map-contours",
                self.contours,
                self.dimension == Dimension::Nether,
                cx,
                |this, on| this.contours = on,
            ))
            .child(
                div()
                    .mt_3()
                    .pt_3()
                    .border_t_1()
                    .border_color(surfaces.border)
                    .child(self.saved_markers(cx)),
            );
        Some(panel.into_any_element())
    }

    fn action(
        &self,
        id: &'static str,
        icon: impl Into<axlauncher_ui::Icon>,
        key: &'static str,
        active: bool,
        cx: &Context<'_, Self>,
    ) -> Button {
        let button = if active {
            tonal_button(id, false, cx)
        } else {
            secondary_button(id, false, cx)
        };
        button
            .h(px(40.))
            .min_w(px(ACTION_WIDTH))
            .icon(icon.into())
            .label(tr(cx, key))
    }

    pub(super) fn bottom_toolbar(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let terrain = self
            .action(
                "map-terrain",
                DesignIcon::Layers,
                "seed-map.terrain",
                self.terrain,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.terrain = !this.terrain;
                this.generate(cx);
            }));
        let grid = self
            .action(
                "map-grid",
                DesignIcon::LayoutGrid,
                "seed-map.show-grid",
                self.chrome.grid,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.chrome.grid = !this.chrome.grid;
                cx.notify();
            }));
        let nearby = self
            .action(
                "map-nearby",
                IconName::Search,
                "seed-map.search-nearby",
                false,
                cx,
            )
            .disabled(self.markers().is_empty())
            .on_click(cx.listener(|this, _, window, cx| this.nearest_feature(window, cx)));
        floating(cx)
            .left(px(EDGE))
            .right(px(EDGE))
            .bottom(px(EDGE))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px(px(10.))
            .py(px(8.))
            .child(self.biome_cluster(window, cx))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .ml_auto()
                    .gap_2()
                    .child(terrain)
                    .child(grid)
                    .child(nearby),
            )
            .into_any_element()
    }
}
