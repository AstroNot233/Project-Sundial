// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Ore candidates on the canvas, their hit testing, popup details and status chip.

use super::ores::{Hit, ORE_MAX_SCALE, label_key};
use crate::i18n::tr;
use crate::panel::lab::{
    Lab, Mode, Pick,
    markers::{completion_badge, icon_scale},
};

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, Bounds, CheckboxState, Context, Corners, Pixels, Point, SurfaceLevels, Window,
    div, fill, outline, point, px, quiet_checkbox, rgb, rgba, size, v_flex,
};

/// Candidates outside the view by more than this are skipped.
const CULL: f32 = 20.;
const FALLBACK_FILL: u32 = 0xB6B7BA;
const STROKE: u32 = 0x0F1214D1;
const SELECTED_STROKE: u32 = 0xFFFFFF;

/// Side of a candidate square: about one block when zoomed in, never under 10 px.
fn marker_side(scale: f64, selected: bool) -> f32 {
    let base = (1.2 / scale).clamp(10., 18.) as f32;
    (base + if selected { 4. } else { 0. }) * icon_scale(scale)
}

impl Lab {
    fn selected_ore(&self) -> Option<Hit> {
        match self.pick {
            Pick::Ore(hit) => Some(hit),
            _ => None,
        }
    }

    fn ore_point(&self, hit: Hit) -> Point<Pixels> {
        self.camera.screen([hit.at[0], hit.at[2]])
    }

    pub(in crate::panel::lab) fn paint_ores(&self, window: &mut Window, cx: &App) {
        if self.mode != Mode::Ores || self.camera.scale > ORE_MAX_SCALE {
            return;
        }
        let mined = self.mined(cx);
        let view = self.camera.bounds.dilate(px(CULL));
        let visible = self
            .ores
            .hits()
            .filter(|hit| view.contains(&self.ore_point(**hit)));
        for &hit in visible {
            self.paint_ore(hit, mined.contains(&hit.key()), window);
        }
    }

    fn paint_ore(&self, hit: Hit, mined: bool, window: &mut Window) {
        let center = self.ore_point(hit);
        let selected = self.selected_ore() == Some(hit);
        let side = marker_side(self.camera.scale, selected);
        let rect = Bounds::centered_at(center, size(px(side), px(side)));
        match self.ore_art.texture(hit.kind, hit.at[1], mined) {
            Some(image) => {
                let painted = window.paint_image(rect, rect, Corners::default(), image, 0, false);
                painted.unwrap_or_else(|error| tracing::warn!(%error, "Could not paint ore"));
            }
            None => window.paint_quad(fill(
                rect,
                rgb(FALLBACK_FILL).opacity(if mined { 0.42 } else { 0.78 }),
            )),
        }
        let (stroke, width) = if selected {
            (rgb(SELECTED_STROKE), 2.5)
        } else {
            (rgba(STROKE), 1.5)
        };
        window.paint_quad(
            outline(rect, stroke, axlauncher_ui::BorderStyle::default()).border_widths(px(width)),
        );
        if mined {
            completion_badge(window, center + point(px(side / 2.), px(-side / 2.)));
        }
    }

    /// The candidate square under the pointer, nearest first.
    pub(in crate::panel::lab) fn ore_at(&self, at: Point<Pixels>) -> Option<Hit> {
        if self.mode != Mode::Ores || self.camera.scale > ORE_MAX_SCALE {
            return None;
        }
        let half = marker_side(self.camera.scale, false) / 2.;
        let distance = |hit: &Hit| {
            let delta = self.ore_point(*hit) - at;
            f32::from(delta.x).abs().max(f32::from(delta.y).abs())
        };
        self.ores
            .hits()
            .filter(|hit| distance(hit) <= half)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .copied()
    }

    pub(in crate::panel::lab) fn select_ore(&mut self, hit: Hit) {
        self.pin = Some([hit.at[0], hit.at[2]]);
        self.pick = Pick::Ore(hit);
    }

    pub(in crate::panel::lab) fn ore_title(hit: Hit, cx: &App) -> String {
        tr(cx, label_key(hit.kind)).to_owned()
    }

    /// The candidate notice and the Y span the prediction covers.
    pub(in crate::panel::lab) fn ore_details(
        &self,
        hit: Hit,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let y = hit.at[1].to_string();
        let coverage = tr(cx, "seed-map.ore-coverage")
            .replace("{min}", &y)
            .replace("{max}", &y);
        let chip = |id: &'static str, text: String| {
            div()
                .id(id)
                .px_2()
                .py_1()
                .rounded_sm()
                .bg(surfaces.card)
                .text_xs()
                .child(text)
        };
        v_flex()
            .mt_2()
            .gap_1()
            .child(chip(
                "map-ore-candidate",
                tr(cx, "seed-map.ore-candidate").to_owned(),
            ))
            .child(chip("map-ore-coverage", coverage))
            .into_any_element()
    }

    pub(in crate::panel::lab) fn mined_toggle(
        &self,
        hit: Hit,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let state = if self.mined(cx).contains(&hit.key()) {
            CheckboxState::Checked
        } else {
            CheckboxState::Unchecked
        };
        let toggle = cx.listener(move |this, _: &(), _, cx| this.toggle_mined(hit, cx));
        quiet_checkbox(
            "map-ore-mined",
            tr(cx, "seed-map.mined"),
            state,
            false,
            window,
            cx,
        )
        .on_change(move |_, _, window, cx| toggle(&(), window, cx))
        .into_any_element()
    }
}
