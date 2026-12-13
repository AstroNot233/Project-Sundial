// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The configuration card: edition, version, seed tools, dimension, coordinates and depth.

use super::{Lab, pickers::dimension_label};
use crate::i18n::tr;
use axlauncher_core::desktop::seed_map::Dimension;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Context, DesignIcon, Div, IconName, IntoElement, Label,
    SurfaceLevels, compact_select, div, h_flex, primary_button, px, relative, secondary_button,
    square_icon_button, text_input, v_flex,
};

/// The original grid splits the first row 0.8 : 0.45 : 1.75.
const EDITION_SHARE: f32 = 0.8 / 3.;
const VERSION_SHARE: f32 = 0.45 / 3.;
const DIMENSIONS: [Dimension; 3] = [Dimension::Overworld, Dimension::Nether, Dimension::End];
/// Every control in the second row shares the original 2.5rem height.
/// Dimensions the selected release cannot generate stay visible but inert.
const UNSUPPORTED_OPACITY: f32 = 0.45;
const ROW_HEIGHT: f32 = 40.;

fn group(label: &'static str, control: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .min_w_0()
        .gap(px(5.))
        .child(
            Label::new(tr(cx, label))
                .id(label)
                .text_xs()
                .font_weight(axlauncher_ui::FontWeight::BOLD)
                .text_color(cx.theme().muted_foreground),
        )
        .child(div().w_full().child(control))
}

fn axis_prefix(axis: &'static str, cx: &App) -> impl IntoElement + use<> {
    Label::new(axis)
        .id(axis)
        .text_xs()
        .font_weight(axlauncher_ui::FontWeight::EXTRA_BOLD)
        .text_color(cx.theme().muted_foreground)
}

impl Lab {
    pub(super) fn configuration(&self, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        v_flex()
            .flex_shrink_0()
            .gap_3()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.card)
            .child(self.primary_row(cx))
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(surfaces.border)
                    .child(self.secondary_row(cx)),
            )
            .into_any_element()
    }

    fn primary_row(&self, cx: &Context<'_, Self>) -> AnyElement {
        let edition = compact_select(&self.edition, false, cx)
            .id("map-edition")
            .accessibility_label(tr(cx, "seed-map.edition"))
            .w_full();
        let version = compact_select(&self.version, false, cx)
            .id("map-version")
            .accessibility_label(tr(cx, "seed-map.version"))
            .w_full();
        h_flex()
            .w_full()
            .gap_3()
            .items_end()
            .child(
                group("seed-map.edition", edition, cx)
                    .w(relative(EDITION_SHARE))
                    .min_w(px(176.)),
            )
            .child(
                group("seed-map.version", version, cx)
                    .w(relative(VERSION_SHARE))
                    .min_w(px(112.)),
            )
            .child(
                group("seed-map.seed", self.seed_row(cx), cx)
                    .flex_1()
                    .min_w(px(288.)),
            )
            .into_any_element()
    }

    fn seed_row(&self, cx: &Context<'_, Self>) -> AnyElement {
        let input = text_input(&self.seed, false, cx)
            .id("map-seed")
            .aria_label(tr(cx, "seed-map.seed"))
            .prefix(
                axlauncher_ui::Icon::new(DesignIcon::Hash).text_color(cx.theme().muted_foreground),
            )
            .w_full();
        let random = square_icon_button(
            "map-random-seed",
            IconName::RefreshCw,
            tr(cx, "seed-map.random-seed"),
            false,
            cx,
        )
        .on_click(cx.listener(|this, _, window, cx| this.randomize_seed(window, cx)));
        let import = secondary_button("map-import-world", false, cx)
            .icon(DesignIcon::Download)
            .label(tr(cx, "seed-map.import-from-instance"))
            .on_click(cx.listener(|this, _, window, cx| this.import_world(window, cx)));
        h_flex()
            .w_full()
            .gap_2()
            .child(div().flex_1().min_w_0().child(input))
            .child(random)
            .child(self.history_menu(cx))
            .child(import)
            .into_any_element()
    }

    fn dimension_switch(&self, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let mut row = h_flex()
            .h(px(ROW_HEIGHT))
            .rounded_md()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.raised)
            .overflow_hidden();
        for (index, dimension) in DIMENSIONS.into_iter().enumerate() {
            row = row.child(self.dimension_option(index, dimension, cx));
        }
        row.into_any_element()
    }

    fn dimension_option(
        &self,
        index: usize,
        dimension: Dimension,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let selected = dimension == self.dimension;
        let supported = self.dimension_supported(dimension, cx);
        let pick = cx.listener(move |this, _: &axlauncher_ui::ClickEvent, window, cx| {
            this.select_dimension(dimension, window, cx)
        });
        let (fill, ink) = if selected {
            (cx.theme().primary, cx.theme().primary_foreground)
        } else {
            (surfaces.raised, cx.theme().foreground)
        };
        div()
            .id(("map-dimension", index))
            .h_full()
            .min_w(px(88.))
            .px_3()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .font_weight(axlauncher_ui::FontWeight::SEMIBOLD)
            .bg(fill)
            .text_color(ink)
            .when(!supported, |option| option.opacity(UNSUPPORTED_OPACITY))
            .when(supported && !selected, |option| {
                option
                    .cursor_pointer()
                    .hover(|o| o.bg(surfaces.overlay))
                    .on_click(pick)
            })
            .child(dimension_label(dimension, cx))
            .into_any_element()
    }

    fn coordinate_row(&self, cx: &Context<'_, Self>) -> AnyElement {
        let [east, south] = &self.coordinates;
        let field = |state, axis: &'static str| {
            div().flex_1().min_w_0().child(
                text_input(state, false, cx)
                    .id(axis)
                    .aria_label(axis)
                    .prefix(axis_prefix(axis, cx))
                    .h(px(ROW_HEIGHT))
                    .w_full(),
            )
        };
        let go = primary_button("map-go", false, cx)
            .h(px(ROW_HEIGHT))
            .icon(DesignIcon::Compass)
            .label(tr(cx, "seed-map.go"))
            .on_click(cx.listener(|this, _, _, cx| this.go_to_coordinates(cx)));
        h_flex()
            .w_full()
            .gap_2()
            .child(field(east, "X"))
            .child(field(south, "Z"))
            .child(go)
            .into_any_element()
    }

    fn secondary_row(&self, cx: &Context<'_, Self>) -> AnyElement {
        let depth = compact_select(&self.depth, false, cx)
            .id("map-depth")
            .accessibility_label(tr(cx, "seed-map.depth"))
            .h(px(ROW_HEIGHT));
        h_flex()
            .w_full()
            .gap_3()
            .items_end()
            .child(group("seed-map.dimension", self.dimension_switch(cx), cx).flex_shrink_0())
            .child(
                group("seed-map.coordinates", self.coordinate_row(cx), cx)
                    .flex_1()
                    .min_w(px(320.)),
            )
            .when(
                self.dimension == Dimension::Overworld && !self.underground_mode(),
                |row| {
                    row.child(
                        group("seed-map.depth", depth, cx)
                            .w(px(168.))
                            .flex_shrink_0(),
                    )
                },
            )
            .into_any_element()
    }
}
