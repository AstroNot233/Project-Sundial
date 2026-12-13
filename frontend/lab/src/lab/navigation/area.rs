// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Right-drag selects a rectangular area for analysis.

use super::Lab;
use axlauncher_ui::{Context, Pixels, Point, Window};

/// A drag must travel this far before it selects an area instead of opening the marker draft.
const AREA_THRESHOLD: f32 = 4.;

/// Orders two corners into an inclusive minimum and maximum block.
pub(super) fn normalized([a, b]: [[i32; 2]; 2]) -> [[i32; 2]; 2] {
    [
        [a[0].min(b[0]), a[1].min(b[1])],
        [a[0].max(b[0]), a[1].max(b[1])],
    ]
}

impl Lab {
    pub(super) fn drag_area(
        &mut self,
        start: Point<Pixels>,
        at: Point<Pixels>,
        cx: &mut Context<'_, Self>,
    ) {
        let delta = at - start;
        if f32::from(delta.x).hypot(f32::from(delta.y)) <= AREA_THRESHOLD {
            return;
        }
        let corner = |p| self.camera.world(p).map(|v: f64| v.floor() as i32);
        self.area.drag = Some([corner(start), corner(at)]);
        cx.notify();
    }

    pub(super) fn finish_area(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(corners) = self.area.drag.take() else {
            return;
        };
        let rect = normalized(corners);
        self.area.selected = Some(rect);
        self.pin = None;
        self.drafting = false;
        self.details = None;
        if self.analysis_allowed() {
            self.open_analysis(rect, window, cx);
        }
        cx.notify();
    }

    /// The rectangle to draw: the live drag, else the selected area.
    pub(super) fn area_corners(&self) -> Option<[[i32; 2]; 2]> {
        let [min, max] = normalized(self.area.drag.or(self.area.selected)?);
        Some([min, [max[0] + 1, max[1] + 1]])
    }
}
