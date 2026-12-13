// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The map canvas element, its input wiring and marker hit testing.

use super::{Camera, Lab};

use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, IntoElement, MouseButton, MouseMoveEvent,
    Pixels, Window, canvas, div,
};

impl Lab {
    pub(super) fn stage(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let cursor = if self.drag.is_some() {
            CursorStyle::ClosedHand
        } else if self.chrome.measuring {
            CursorStyle::Crosshair
        } else {
            CursorStyle::OpenHand
        };
        div()
            .id("seed-map")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .cursor(cursor)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::start))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::start))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::release))
            .on_mouse_up_out(MouseButton::Right, cx.listener(Self::release))
            .on_mouse_move(cx.listener(Self::track))
            .on_hover(cx.listener(Self::hover))
            .on_scroll(cx.listener(Self::scroll))
            .on_pinch(cx.listener(Self::pinch))
            .child(self.surface(cx))
    }

    fn hover(&mut self, over: &bool, _: &mut Window, cx: &mut Context<'_, Self>) {
        if !over && self.drag.is_none() {
            self.pointer = None;
            cx.notify();
        }
    }

    fn resize(&mut self, area: &Bounds<Pixels>, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.camera.bounds = *area;
        self.camera.density = window.scale_factor();
        self.refresh(cx);
    }

    fn surface(&self, cx: &Context<'_, Self>) -> impl IntoElement + use<> {
        let camera = self.camera;
        let resize = cx.listener(Self::resize);
        let view = cx.entity();
        let drag = self.drag.as_ref().map(|_| cx.listener(Self::track));
        canvas(
            move |area, window, cx| {
                resize_if_needed(camera, area, window, cx, resize);
            },
            move |area, (), window, cx| {
                view.read(cx).paint(window, cx);
                drag.into_iter()
                    .for_each(|listen| capture_motion(area, window, listen));
            },
        )
        .size_full()
    }
}

fn resize_if_needed(
    camera: Camera,
    area: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
    resize: impl FnOnce(&Bounds<Pixels>, &mut Window, &mut App) + 'static,
) {
    if camera.bounds != area || camera.density != window.scale_factor() {
        window.defer(cx, move |window, cx| resize(&area, window, cx));
    }
}

fn capture_motion(
    area: Bounds<Pixels>,
    window: &mut Window,
    drag: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
) {
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && !area.contains(&event.position) {
            drag(event, window, cx);
        }
    });
}
