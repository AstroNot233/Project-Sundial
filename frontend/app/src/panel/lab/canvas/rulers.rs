// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Edge labels give the visible world range without hovering the map.

use super::Lab;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{ActiveTheme, AnyElement, App, Div, Label, div, h_flex, px, v_flex};

/// Keeps the top labels clear of the corner controls.
const EDGE_INSET: f32 = 56.;
/// Labels along the top edge, spread evenly from the left to the right edge.
const X_LABELS: i32 = 5;
/// Labels along the left edge, centered in equal bands.
const Z_LABELS: i32 = 3;

/// Evenly spaced world coordinates; `centered` places them in the middle of each band.
pub(super) fn ticks(min: f64, span: f64, count: i32, centered: bool) -> Vec<i64> {
    let bands = if centered { count } else { count - 1 };
    let offset = if centered { 0.5 } else { 0. };
    (0..count)
        .map(|index| (min + (f64::from(index) + offset) * span / f64::from(bands)).round() as i64)
        .collect()
}

impl Lab {
    pub(super) fn coordinate_rulers(&self, cx: &App) -> [AnyElement; 2] {
        let camera = self.camera;
        let [left, top] = camera.world(camera.bounds.origin);
        let [right, bottom] = camera.world(camera.bounds.bottom_right());
        // Each label needs its own element ID: GPUI derives text IDs from the call site.
        let label = |id: (&'static str, usize), value: i64, edge: Div| {
            edge.id(id)
                .px_1p5()
                .py_0p5()
                .text_xs()
                .font_weight(axlauncher_ui::FontWeight::BOLD)
                .bg(cx.theme().background.opacity(0.9))
                .border_1()
                .border_color(cx.theme().border)
                .shadow_sm()
                .child(Label::new(value.to_string()))
        };
        let horizontal = h_flex()
            .absolute()
            .top_0()
            .left(px(EDGE_INSET))
            .right(px(EDGE_INSET))
            .justify_between()
            .children(
                ticks(left, right - left, X_LABELS, false)
                    .into_iter()
                    .enumerate()
                    .map(|(i, x)| label(("ruler-x", i), x, div().rounded_b_sm())),
            );
        let vertical = v_flex()
            .absolute()
            .left_0()
            .top_12()
            .bottom_12()
            .justify_between()
            .items_start()
            .children(
                ticks(top, bottom - top, Z_LABELS, true)
                    .into_iter()
                    .enumerate()
                    .map(|(i, z)| label(("ruler-z", i), z, div().rounded_r_sm())),
            );
        [horizontal.into_any_element(), vertical.into_any_element()]
    }
}

/// Chunk labels need this much room between grid lines to stay legible.
const CHUNK_LABEL_ROOM: f32 = 28.;

impl Lab {
    /// Chunk numbers along the grid, matching the original top and left placement.
    pub(super) fn chunk_labels(&self) -> Vec<AnyElement> {
        let camera = self.camera;
        let step = super::paint::grid_step(camera.scale);
        if !self.chrome.chunk_grid || (f64::from(step) / camera.scale) < f64::from(CHUNK_LABEL_ROOM)
        {
            return Vec::new();
        }
        let [left, top] = camera
            .world(camera.bounds.origin)
            .map(|v| (v.floor() as i32).div_euclid(step) * step);
        let [right, bottom] = camera
            .world(camera.bounds.bottom_right())
            .map(|v| v.ceil() as i32);
        let label = |id: (&'static str, usize), text: i32| {
            div()
                .id(id)
                .absolute()
                .text_size(px(11.))
                .text_color(axlauncher_ui::rgba(0xFFFFFFD6))
                .child(text.to_string())
        };
        let mut labels = Vec::new();
        for (i, x) in (left..=right).step_by(step as usize).enumerate() {
            let at = camera.screen([x, 0]).x - camera.bounds.origin.x;
            labels.push(
                label(("chunk-x", i), x.div_euclid(16))
                    .left(at + px(4.))
                    .top(px(2.))
                    .into_any_element(),
            );
        }
        for (i, z) in (top..=bottom).step_by(step as usize).enumerate() {
            let at = camera.screen([0, z]).y - camera.bounds.origin.y;
            labels.push(
                label(("chunk-z", i), z.div_euclid(16))
                    .left(px(4.))
                    .top(at - px(16.))
                    .into_any_element(),
            );
        }
        labels
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/frontend/app/src/panel/lab/canvas/rulers.rs"]
mod tests;
