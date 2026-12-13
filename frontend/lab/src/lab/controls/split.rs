// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The resizable split between the map and the details pane.

use super::Lab;
use crate::i18n::tr;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Bounds, Context, CursorStyle, KeyDownEvent, MouseButton, MouseMoveEvent, Pixels,
    SurfaceLevels, Window, canvas, div, px, relative,
};
use std::{cell::Cell, rc::Rc};

/// The map keeps this share of the width when details open.
pub(super) const DEFAULT_FRACTION: f32 = 0.62;
/// Below this width the details pane stacks under the map.
const NARROW: f32 = 760.;
const STACKED_MAP: f32 = 0.45;
const KEY_STEP: f32 = 0.03;

pub(super) struct Split {
    pub fraction: f32,
    pub dragging: bool,
    pub bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Default for Split {
    fn default() -> Self {
        Self {
            fraction: DEFAULT_FRACTION,
            dragging: false,
            bounds: Rc::default(),
        }
    }
}

impl Split {
    fn width(&self) -> f32 {
        f32::from(self.bounds.get().size.width).max(1.)
    }

    pub fn narrow(&self) -> bool {
        self.width() < NARROW
    }

    /// Keeps at least 320 px of map and 296 px of details, within 35%–72%.
    pub fn clamp(&self, fraction: f32) -> f32 {
        let width = self.width();
        let minimum = (320. / width).max(0.35);
        let maximum = (1. - 296. / width).min(0.72);
        fraction.clamp(minimum, maximum.max(minimum))
    }

    pub fn map_share(&self) -> f32 {
        if self.narrow() {
            STACKED_MAP
        } else {
            self.clamp(self.fraction)
        }
    }
}

impl Lab {
    /// Measures the split container so drags convert to a width fraction.
    pub(super) fn split_probe(&self) -> AnyElement {
        let bounds = self.split.bounds.clone();
        canvas(move |area, _, _| bounds.set(area), |_, (), _, _| {})
            .absolute()
            .size_full()
            .into_any_element()
    }

    pub(super) fn split_drag(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.split.dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.split.dragging = false;
            return;
        }
        let bounds = self.split.bounds.get();
        let offset = f32::from(event.position.x - bounds.origin.x);
        self.split.fraction = self.split.clamp(offset / self.split.width());
        cx.notify();
    }

    fn split_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let fraction = match event.keystroke.key.as_str() {
            "left" => self.split.fraction - KEY_STEP,
            "right" => self.split.fraction + KEY_STEP,
            "home" => 0.,
            "end" => 1.,
            _ => return,
        };
        self.split.fraction = self.split.clamp(fraction);
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn divider(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        if !self.side_open() || self.split.narrow() {
            return None;
        }
        let surfaces = SurfaceLevels::current(cx);
        let divider = div()
            .id("seed-map-details-divider")
            .role(axlauncher_ui::Role::Splitter)
            .aria_label(tr(cx, "seed-map.split.resize"))
            .w_2()
            .h_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::ResizeColumn)
            .border_x_1()
            .border_color(surfaces.border)
            .bg(surfaces.raised)
            .hover(|d| d.bg(surfaces.overlay))
            .track_focus(&self.split_focus)
            .on_key_down(cx.listener(Self::split_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.start_split(cx)),
            )
            .on_click(
                cx.listener(|this, event: &axlauncher_ui::ClickEvent, _, cx| {
                    this.reset_split(event, cx)
                }),
            )
            .child(div().w(px(2.)).h_8().rounded_sm().bg(surfaces.border));
        Some(divider.into_any_element())
    }

    fn start_split(&mut self, cx: &mut Context<'_, Self>) {
        self.split.dragging = true;
        cx.stop_propagation();
    }

    fn reset_split(&mut self, event: &axlauncher_ui::ClickEvent, cx: &mut Context<'_, Self>) {
        if event.click_count() == 2 {
            self.split.fraction = self.split.clamp(DEFAULT_FRACTION);
            cx.notify();
        }
    }

    /// The map pane's share of the split, or all of it while no details are open.
    pub(super) fn map_basis(&self) -> Option<axlauncher_ui::DefiniteLength> {
        self.side_open().then(|| relative(self.split.map_share()))
    }
}
