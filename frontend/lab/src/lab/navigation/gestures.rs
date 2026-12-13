// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::Lab;
use axlauncher_ui::{
    Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Point,
    ScrollDelta, ScrollEvent, Window,
};

/// Browser wheels report about 100 px per notch, which Windows spreads over three lines.
const WHEEL_LINE_PIXELS: f64 = 100. / 3.;
const WHEEL_PIXELS_PER_ZOOM: f64 = 600.;
const WHEEL_LIMIT: f64 = 300.;

pub(super) struct Drag {
    start: Point<Pixels>,
    center: [f64; 2],
    button: MouseButton,
    moved: bool,
}

impl Lab {
    pub(super) fn start(
        &mut self,
        event: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.zoom_target = None;
        self.drag = Some(Drag {
            start: event.position,
            center: self.camera.center,
            button: event.button,
            moved: false,
        });
        self.pointer = Some(event.position);
        cx.notify();
    }

    pub(super) fn track(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.pointer = Some(event.position);
        if self
            .drag
            .as_ref()
            .is_some_and(|drag| event.pressed_button == Some(drag.button))
        {
            self.pan(event.position, cx);
            return;
        }
        if self.drag.is_some() {
            self.drag = None;
            self.sync_center(window, cx);
        }
        cx.notify();
    }

    fn pan(&mut self, position: Point<Pixels>, cx: &mut Context<'_, Self>) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let delta = position - drag.start;
        let dx = f64::from(f32::from(delta.x));
        let dz = f64::from(f32::from(delta.y));
        drag.moved |= dx.abs().max(dz.abs()) > 3.;
        if !drag.moved {
            return;
        }
        let (start, button, [x, z]) = (drag.start, drag.button, drag.center);
        if button == MouseButton::Right {
            self.drag_area(start, position, cx);
            return;
        }
        self.camera
            .move_to([x - dx * self.camera.scale, z - dz * self.camera.scale]);
        self.refresh(cx);
    }

    pub(super) fn release(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.drag.as_ref().is_some_and(|d| d.button == event.button) {
            return;
        }
        self.pan(event.position, cx);
        let Some(drag) = self.drag.take() else {
            return;
        };
        if drag.moved && event.button == MouseButton::Right {
            self.finish_area(window, cx);
        } else if drag.moved {
            self.sync_center(window, cx);
        } else if event.button == MouseButton::Right {
            self.draft_at(event.position, cx);
        } else if event.click_count == 2 {
            self.zoom(event.position, 2., window, cx);
        } else {
            self.select_at(event.position, window, cx);
        }
        if !self.camera.bounds.contains(&event.position) {
            self.pointer = None;
        }
        cx.notify();
    }

    pub(super) fn scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // The original map converts wheel pixels to log4 zoom at 600 px per step.
        let pixels = match event.delta {
            ScrollDelta::Pixels(delta) => f64::from(f32::from(delta.y)),
            ScrollDelta::Lines(lines) => f64::from(lines.y) * WHEEL_LINE_PIXELS,
        };
        let zoom = pixels.clamp(-WHEEL_LIMIT, WHEEL_LIMIT) / WHEEL_PIXELS_PER_ZOOM;
        self.zoom(event.position, 4_f64.powf(zoom), window, cx);
        cx.stop_propagation();
    }

    pub(super) fn pinch(
        &mut self,
        event: &PinchEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.zoom_target = None;
        self.camera
            .zoom(event.position, f64::from(1. + event.delta.max(-0.9)));
        self.sync_center(window, cx);
        self.refresh(cx);
        cx.stop_propagation();
    }
}
