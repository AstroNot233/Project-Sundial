// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Page frame: header, configuration card, error banner and the map experience.

use super::{Lab, pickers::dimension_label};
use crate::i18n::tr;
use axlauncher_core::desktop::seed_map::InvalidSlice;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Context, IconName, IntoElement, Label, Render, SurfaceLevels,
    Window, div, h_flex, open_quiet_dialog, px, secondary_button, square_icon_button, v_flex,
};

/// Formats blocks per pixel the way the original scale badge does.
pub(super) fn scale_text(scale: f64) -> String {
    if scale >= 10. {
        return format!("{}", scale.round());
    }
    let text = format!("{scale:.2}");
    text.strip_suffix(".00").map_or(text.clone(), str::to_owned)
}

impl Lab {
    fn header(&self, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let version = self
            .version
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or_default();
        let subtitle = format!(
            "{} {version} · {}",
            if self.large_biomes(cx) {
                tr(cx, "seed-map.edition.java-large-biomes")
            } else {
                tr(cx, "seed-map.edition.java")
            },
            dimension_label(self.dimension, cx)
        );
        let scale = tr(cx, "seed-map.map-scale").replace("{scale}", &scale_text(self.camera.scale));
        let badge = div()
            .min_w(px(120.))
            .px(px(9.))
            .py(px(5.))
            .rounded_sm()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.card)
            .text_color(cx.theme().muted_foreground)
            .text_xs()
            .font_weight(axlauncher_ui::FontWeight::BOLD)
            .flex()
            .justify_center()
            .child(scale);
        let info = square_icon_button(
            "map-copyright",
            IconName::Info,
            tr(cx, "seed-map.copyright.open"),
            false,
            cx,
        )
        .on_click(|_, window, cx| open_copyright(window, cx));
        h_flex()
            .min_h_9()
            .flex_shrink_0()
            .justify_between()
            .gap_3()
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        Label::new(tr(cx, "seed-map.title"))
                            .text_xl()
                            .font_weight(axlauncher_ui::FontWeight::BOLD),
                    )
                    .child(
                        Label::new(subtitle)
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                    ),
            )
            .child(h_flex().gap_2().child(badge).child(info))
            .into_any_element()
    }

    fn error_banner(&self, error: &InvalidSlice, cx: &Context<'_, Self>) -> AnyElement {
        let danger = cx.theme().danger;
        let retry = secondary_button("map-retry", false, cx)
            .icon(IconName::RefreshCw)
            .label(tr(cx, "seed-map.retry-map"))
            .on_click(cx.listener(|this, _, _, cx| this.generate(cx)));
        v_flex()
            .flex_shrink_0()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(danger)
            .bg(danger.opacity(0.14))
            .child(
                h_flex()
                    .gap_2()
                    .child(axlauncher_ui::Icon::new(IconName::CircleX).text_color(danger))
                    .child(
                        Label::new(tr(cx, "seed-map.map-failed"))
                            .font_weight(axlauncher_ui::FontWeight::BOLD),
                    ),
            )
            .child(Label::new(error_message(error, cx)).text_sm())
            .child(h_flex().child(retry))
            .into_any_element()
    }

    fn side_panel(&self) -> Option<AnyElement> {
        let area = self.area.panel.clone().map(IntoElement::into_any_element);
        area.or_else(|| self.details.clone().map(IntoElement::into_any_element))
    }

    fn experience(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let narrow = self.split.narrow();
        let basis = self.map_basis();
        let map = div()
            .id("seed-map-shell")
            .relative()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .when(basis.is_none(), |map| map.flex_1().size_full())
            .when_some(basis.filter(|_| !narrow), |map, basis| {
                map.flex_none().h_full().w(basis)
            })
            .when_some(basis.filter(|_| narrow), |map, basis| {
                map.flex_none().w_full().h(basis)
            })
            .bg(surfaces.card);
        let map = match self.underground.clone() {
            Some(fly) => map.child(fly),
            None => self.map_layers(map, window, cx),
        };
        self.split_view(map, narrow, window, cx)
    }

    fn map_layers(
        &self,
        map: axlauncher_ui::Stateful<axlauncher_ui::Div>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> axlauncher_ui::Stateful<axlauncher_ui::Div> {
        map.child(self.stage(cx))
            .children(self.chunk_labels())
            .children(self.structure_badges(cx))
            .children(self.custom_pins(cx))
            .children(self.coordinate_rulers(cx))
            .children(self.selection_mark())
            .child(self.zoom_stack(cx))
            .child(self.tool_stack(cx))
            .children(self.status_chips(cx))
            .children(self.selection_popup(window, cx))
            .children(self.settings_panel(cx))
            .child(self.bottom_toolbar(window, cx))
    }

    fn split_view(
        &self,
        map: axlauncher_ui::Stateful<axlauncher_ui::Div>,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        v_flex()
            .flex_1()
            .min_h(px(320.))
            .rounded_md()
            .child(self.layer_strip(window, cx))
            .child(
                div()
                    .id("seed-map-split")
                    .relative()
                    .flex()
                    .when(narrow, |split| split.flex_col())
                    .flex_1()
                    .min_h_0()
                    .rounded_b_md()
                    .border_x_1()
                    .border_b_1()
                    .border_color(surfaces.border)
                    .overflow_hidden()
                    .on_mouse_move(cx.listener(Self::split_drag))
                    .child(self.split_probe())
                    .child(map)
                    .children(self.divider(cx))
                    .children(self.side_panel()),
            )
            .into_any_element()
    }
}

impl Render for Lab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let expanded = self.chrome.expanded;
        let surfaces = SurfaceLevels::current(cx);
        if self.mode == super::Mode::Ores {
            self.sync_range_sliders(window, cx);
        }
        self.sync_underground(window, cx);
        v_flex()
            .id("seed-map-page")
            .size_full()
            .min_h_0()
            .p(px(if expanded { 12. } else { 16. }))
            .gap_3()
            .bg(surfaces.floor)
            .when(!expanded, |page| {
                page.child(self.header(cx)).child(self.configuration(cx))
            })
            .when_some(self.notice.clone(), |page, notice| {
                page.child(Label::new(notice).text_sm().text_color(cx.theme().warning))
            })
            .when_some(self.error.as_ref().filter(|_| !expanded), |page, error| {
                page.child(self.error_banner(error, cx))
            })
            .child(self.experience(window, cx))
    }
}

fn open_copyright(window: &mut Window, cx: &mut App) {
    open_quiet_dialog(window, cx, |dialog, _, cx| {
        let section = |heading: &'static str, body: &'static str| {
            v_flex()
                .gap_1()
                .child(
                    Label::new(tr(cx, heading))
                        .id(heading)
                        .font_weight(axlauncher_ui::FontWeight::BOLD),
                )
                .child(
                    Label::new(tr(cx, body))
                        .id(body)
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
        };
        dialog.title(tr(cx, "seed-map.copyright.title")).child(
            v_flex()
                .gap_4()
                .child(section(
                    "seed-map.copyright.engine-heading",
                    "seed-map.copyright.engine-body",
                ))
                .child(section(
                    "seed-map.copyright.icons-heading",
                    "seed-map.copyright.icons-body",
                ))
                .child(section(
                    "seed-map.copyright.disclaimer-heading",
                    "seed-map.copyright.disclaimer-body",
                )),
        )
    });
}

fn error_message(error: &InvalidSlice, cx: &App) -> String {
    match error {
        InvalidSlice::Coordinates => tr(cx, "seed-map.range").into(),
        InvalidSlice::Version => tr(cx, "seed-map.version-unavailable").into(),
        InvalidSlice::Engine(reason) => format!("{}: {reason}", tr(cx, "seed-map.failed")),
        InvalidSlice::Seed => tr(cx, "seed-map.invalid").into(),
    }
}
