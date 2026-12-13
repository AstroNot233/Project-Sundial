// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Seed history popover, the saved-marker list and custom marker pins on the map.

use super::{Camera, Lab, Pick};
use crate::i18n::tr;
use axlauncher_core::desktop::seed_map::history::{SavedMarker, SeedEntry, SeedSource};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Context, DesignIcon, Label, ScrollableElement, SurfaceLevels,
    div, h_flex, px, quiet_popover_at, rgb, secondary_button, square_icon_button, v_flex,
};

/// The pin glyph is drawn this large; its tip marks the position.
const PIN_SIZE: f32 = 28.;

fn source_key(entry: &SeedEntry) -> &'static str {
    match entry.source {
        SeedSource::Manual => "seed-map.history-source.manual",
        SeedSource::Random => "seed-map.history-source.random",
        SeedSource::World => "seed-map.history-source.world",
    }
}

impl Lab {
    pub(super) fn history_menu(&self, cx: &Context<'_, Self>) -> AnyElement {
        let trigger = square_icon_button(
            "map-history",
            DesignIcon::Clock,
            tr(cx, "seed-map.history"),
            false,
            cx,
        );
        quiet_popover_at(
            "map-history-popover",
            trigger,
            axlauncher_ui::Anchor::TopRight,
            false,
            cx,
            self.history_content(cx),
        )
    }

    fn history_content(&self, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let clear = secondary_button("map-clear-history", self.history.entries.is_empty(), cx)
            .label(tr(cx, "seed-map.clear-history"))
            .on_click(cx.listener(|this, _, _, cx| this.clear_history(cx)));
        let heading = h_flex()
            .justify_between()
            .gap_2()
            .pb(px(10.))
            .border_b_1()
            .border_color(surfaces.border)
            .child(
                Label::new(tr(cx, "seed-map.history"))
                    .text_sm()
                    .font_weight(axlauncher_ui::FontWeight::BOLD),
            )
            .child(clear);
        let mut body = v_flex()
            .id("map-history-list")
            .gap(px(5.))
            .pt(px(10.))
            .max_h(px(320.))
            .overflow_y_scrollbar();
        if self.history.entries.is_empty() {
            body = body.child(
                Label::new(tr(cx, "seed-map.history-empty"))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .py_5()
                    .text_center(),
            );
        }
        for (index, entry) in self.history.entries.iter().enumerate() {
            body = body.child(self.history_row(index, entry, cx));
        }
        v_flex()
            .w(px(368.))
            .child(heading)
            .child(body)
            .into_any_element()
    }

    fn history_text(&self, entry: &SeedEntry, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let detail = entry
            .label
            .clone()
            .unwrap_or_else(|| tr(cx, source_key(entry)).into());
        let progress = entry.completed.len();
        let badge = (progress > 0).then(|| {
            div()
                .px_1()
                .rounded_sm()
                .text_xs()
                .font_weight(axlauncher_ui::FontWeight::BOLD)
                .bg(surfaces.accent_soft)
                .text_color(surfaces.accent_text)
                .child(format!("✓ {progress}"))
        });
        let meta = Label::new(format!("{} · {detail}", entry.version))
            .text_xs()
            .truncate()
            .text_color(cx.theme().muted_foreground);
        v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .px(px(10.))
            .py_2()
            .child(
                Label::new(entry.seed.clone())
                    .text_sm()
                    .font_weight(axlauncher_ui::FontWeight::BOLD)
                    .truncate(),
            )
            .child(h_flex().gap_1().child(meta).children(badge))
            .into_any_element()
    }

    fn history_row(&self, index: usize, entry: &SeedEntry, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let hover_border = cx.theme().primary.opacity(0.45);
        let remove = square_icon_button(
            ("map-history-remove", index),
            DesignIcon::Trash,
            tr(cx, "seed-map.remove-history-entry"),
            false,
            cx,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.remove_entry(index, cx)));
        h_flex()
            .id(("map-history-entry", index))
            .flex_shrink_0()
            .gap_1()
            .pr_1()
            .rounded_sm()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.overlay)
            .cursor_pointer()
            .hover(move |row| row.bg(surfaces.raised).border_color(hover_border))
            .on_click(cx.listener(move |this, _, window, cx| this.apply_entry(index, window, cx)))
            .child(self.history_text(entry, cx))
            .child(remove)
            .into_any_element()
    }
    pub(super) fn saved_markers(&self, cx: &Context<'_, Self>) -> AnyElement {
        let markers = self.custom_markers(cx);
        let mut list = v_flex().gap_1().child(
            h_flex()
                .mb_2()
                .justify_between()
                .child(
                    Label::new(tr(cx, "seed-map.markers"))
                        .text_sm()
                        .font_weight(axlauncher_ui::FontWeight::BOLD),
                )
                .child(
                    Label::new(markers.len().to_string())
                        .text_xs()
                        .text_color(cx.theme().muted_foreground),
                ),
        );
        if markers.is_empty() {
            list = list.child(
                Label::new(tr(cx, "seed-map.no-markers"))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            );
        }
        for (index, marker) in markers {
            list = list.child(self.saved_marker_row(index, &marker, cx));
        }
        list.into_any_element()
    }

    fn saved_marker_row(
        &self,
        index: usize,
        marker: &SavedMarker,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let at = [marker.x, marker.z];
        let surfaces = SurfaceLevels::current(cx);
        h_flex()
            .gap(px(5.))
            .child(
                h_flex()
                    .id(("map-saved-marker", index))
                    .flex_1()
                    .min_w_0()
                    .gap(px(7.))
                    .p(px(5.))
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(|row| row.bg(surfaces.overlay))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pin = Some(at);
                        this.pick = Pick::Custom(index);
                        this.chrome.settings_open = false;
                        this.center_on(at, window, cx);
                    }))
                    .child(div().size(px(10.)).rounded_full().bg(rgb(marker.color)))
                    .child(
                        Label::new(marker.name.clone())
                            .text_xs()
                            .font_weight(axlauncher_ui::FontWeight::BOLD)
                            .truncate()
                            .flex_1(),
                    )
                    .child(
                        Label::new(format!("{}, {}", marker.x, marker.z))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                    ),
            )
            .child(
                square_icon_button(
                    ("map-saved-marker-remove", index),
                    DesignIcon::Trash,
                    tr(cx, "seed-map.remove-marker"),
                    false,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.remove_marker(index, cx))),
            )
            .into_any_element()
    }

    pub(super) fn swatch(&self, color: u32, cx: &Context<'_, Self>) -> AnyElement {
        let ring = cx.theme().foreground;
        div()
            .id(("map-marker-color", color as usize))
            .size_6()
            .rounded_full()
            .cursor_pointer()
            .bg(rgb(color))
            .when(self.marker_color == color, |dot| {
                dot.border_2().border_color(ring)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.marker_color = color;
                cx.notify();
            }))
            .into_any_element()
    }

    /// Custom markers drawn as elements so their names render with the UI font.
    pub(super) fn custom_pins(&self, cx: &App) -> Vec<AnyElement> {
        let selected = match self.pick {
            Pick::Custom(index) => Some(index),
            _ => None,
        };
        self.custom_markers(cx)
            .into_iter()
            .filter_map(|(index, marker)| {
                custom_pin(index, selected == Some(index), self.camera, marker, cx)
            })
            .collect()
    }
}

fn custom_pin(
    index: usize,
    selected: bool,
    camera: Camera,
    marker: SavedMarker,
    cx: &App,
) -> Option<AnyElement> {
    let at = camera.screen([marker.x, marker.z]);
    if !camera.bounds.dilate(px(PIN_SIZE)).contains(&at) {
        return None;
    }
    let offset = at - camera.bounds.origin;
    let size = if selected { PIN_SIZE + 4. } else { PIN_SIZE };
    let label = div()
        .px_1()
        .rounded_sm()
        .text_xs()
        .font_weight(axlauncher_ui::FontWeight::BOLD)
        .text_color(cx.theme().foreground)
        .bg(cx.theme().background.opacity(0.72))
        .child(marker.name);
    let pin = v_flex()
        .id(("map-custom-pin", index))
        .absolute()
        .items_center()
        .w(px(160.))
        .left(offset.x - px(80.))
        .bottom(camera.bounds.size.height - offset.y)
        .child(label)
        .child(
            axlauncher_ui::Icon::new(DesignIcon::MapPin)
                .size(px(size))
                .text_color(rgb(marker.color)),
        );
    Some(pin.into_any_element())
}
