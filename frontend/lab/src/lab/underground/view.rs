// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The fly view: toolbar, rendered frame, layer toggles and position readout.

use super::{Fly, mesh::Layer, raster};
use crate::i18n::tr;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, AppContext, Context, CursorStyle, IconName, IntoElement, Label,
    MouseButton, QuietSwitch, Render, RenderImage, SurfaceLevels, Window, canvas, div, h_flex, img,
    px, secondary_button, v_flex,
};
use image::{Frame, RgbaImage};
use std::sync::Arc;

/// Frames render at this share of the view size while moving, and in full when still.
const MOVING_SCALE: f32 = 0.5;
/// Blocks drawn before the fog hides them.
const VIEW_DISTANCE: f32 = 112.;

impl Fly {
    /// Starts a frame off the UI thread when the view changed and no frame is in flight.
    fn schedule(&mut self, cx: &mut Context<'_, Self>) {
        let Some(textures) = self
            .textures
            .clone()
            .filter(|_| self.dirty && !self.rendering)
        else {
            return;
        };
        let bounds = self.viewport.get();
        let scale = if self.moving() || self.look.is_some() {
            MOVING_SCALE
        } else {
            1.
        };
        let width = (f32::from(bounds.size.width) * scale) as usize;
        let height = (f32::from(bounds.size.height) * scale) as usize;
        if width < 8 || height < 8 {
            return;
        }
        self.dirty = false;
        self.rendering = true;
        let frame = raster::Frame {
            camera: self.camera,
            width,
            height,
            layers: self.layers,
            distance: VIEW_DISTANCE,
        };
        let chunks = self
            .chunks
            .values()
            .map(|chunk| chunk.faces.clone())
            .collect::<Vec<_>>();
        let job = cx.background_spawn(async move {
            let pixels = raster::render(frame, &chunks, &textures);
            RgbaImage::from_raw(frame.width as u32, frame.height as u32, pixels)
        });
        cx.spawn(async move |view, cx| {
            let pixels = job.await;
            let update = view.update(cx, |fly, cx| fly.present(pixels, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Underground view closed"));
        })
        .detach();
    }

    fn present(&mut self, pixels: Option<RgbaImage>, cx: &mut Context<'_, Self>) {
        self.rendering = false;
        if let Some(old) = self.image.take() {
            cx.drop_image(old, None);
        }
        self.image = pixels.map(|pixels| Arc::new(RenderImage::new(vec![Frame::new(pixels)])));
        cx.notify();
    }

    fn status(&self, cx: &Context<'_, Self>) -> AnyElement {
        let icon = if self.failed.is_some() {
            IconName::TriangleAlert
        } else if self.generating() {
            IconName::RefreshCw
        } else {
            IconName::Check
        };
        let count = tr(cx, "seed-map.underground-3d.chunks")
            .replace("{count}", &self.chunks.len().to_string());
        h_flex()
            .gap_2()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(axlauncher_ui::Icon::new(icon).size_4())
            .child(Label::new(count).id("underground-chunks"))
            .into_any_element()
    }

    fn toolbar(&self, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        h_flex()
            .flex_shrink_0()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(surfaces.border)
            .bg(surfaces.raised)
            .child(
                secondary_button("underground-back", false, cx)
                    .icon(IconName::ArrowLeft)
                    .label(tr(cx, "seed-map.underground-3d.back"))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            )
            .child(
                Label::new(tr(cx, "seed-map.underground-3d.title"))
                    .text_sm()
                    .font_weight(axlauncher_ui::FontWeight::BOLD),
            )
            .child(div().flex_1())
            .child(self.status(cx))
            .into_any_element()
    }

    fn toggle_layer(&mut self, layer: Layer, on: bool, cx: &mut Context<'_, Self>) {
        if on {
            self.layers |= layer.bit();
        } else {
            self.layers &= !layer.bit();
        }
        self.dirty = true;
        cx.notify();
    }

    fn settings(&self, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let toggles = Layer::ALL.map(|layer| {
            let on = self.layers & layer.bit() != 0;
            QuietSwitch::new(
                ("underground-layer", layer as usize),
                tr(cx, layer.label_key()),
                on,
            )
            .on_change(
                cx.listener(move |this, enabled, _, cx| this.toggle_layer(layer, *enabled, cx)),
            )
            .into_any_element()
        });
        let mut notes = Vec::new();
        if self.failed.is_some() {
            notes.push(
                Label::new(tr(cx, "seed-map.underground-3d.failed"))
                    .text_xs()
                    .into_any_element(),
            );
            notes.push(
                h_flex()
                    .child(
                        secondary_button("underground-retry", false, cx)
                            .label(tr(cx, "seed-map.underground-3d.retry"))
                            .on_click(cx.listener(|this, _, _, cx| this.retry(cx))),
                    )
                    .into_any_element(),
            );
        }
        let flags = [
            (self.truncated(), "seed-map.underground-3d.truncated"),
            (self.no_air, "seed-map.underground-3d.no-air"),
        ];
        notes.extend(
            flags
                .into_iter()
                .filter(|(on, _)| *on)
                .map(|(_, key)| Label::new(tr(cx, key)).id(key).text_xs().into_any_element()),
        );
        v_flex()
            .id("underground-settings")
            .absolute()
            .top(px(80.))
            .left(px(12.))
            .w(px(416.))
            .max_w_full()
            .gap_2()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.raised)
            .occlude()
            .children(notes)
            .child(h_flex().flex_wrap().gap_x_4().gap_y_2().children(toggles))
            .into_any_element()
    }

    fn readout(&self, cx: &Context<'_, Self>) -> AnyElement {
        let [x, y, z] = self.camera.at.map(|v| v.floor() as i64);
        let position = tr(cx, "seed-map.underground-3d.position")
            .replace("{x}", &x.to_string())
            .replace("{y}", &y.to_string())
            .replace("{z}", &z.to_string())
            .replace("{speed}", &format!("{}", self.speed));
        let target = self.target().map(|[tx, ty, tz]| {
            tr(cx, "seed-map.underground-3d.target")
                .replace("{x}", &tx.to_string())
                .replace("{y}", &ty.to_string())
                .replace("{z}", &tz.to_string())
        });
        v_flex()
            .absolute()
            .top(px(8.))
            .left(px(8.))
            .px_2()
            .py_1()
            .rounded_lg()
            .bg(SurfaceLevels::current(cx).raised)
            .text_xs()
            .child(Label::new(position).id("underground-position"))
            .children(target.map(|text| Label::new(text).id("underground-target")))
            .into_any_element()
    }

    fn stage(&self, cx: &Context<'_, Self>) -> AnyElement {
        let viewport = self.viewport.clone();
        let probe = canvas(move |bounds, _, _| viewport.set(bounds), |_, (), _, _| {})
            .absolute()
            .size_full();
        let looking = self.look.is_some();
        div()
            .id("underground-stage")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(cx.theme().background)
            .cursor(if looking {
                CursorStyle::Crosshair
            } else {
                CursorStyle::OpenHand
            })
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_modifiers_changed(cx.listener(Self::modifiers))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
            .on_mouse_move(cx.listener(Self::turn))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.release(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.release(cx)),
            )
            .on_scroll(cx.listener(Self::wheel))
            .child(probe)
            .when_some(self.image.clone(), |stage, image| {
                stage.child(img(image).absolute().inset_0().size_full())
            })
            .when(looking, |stage| stage.child(crosshair()))
            .child(self.readout(cx))
            .child(self.settings(cx))
            .when(!self.explored && self.ready, |stage| stage.child(hint(cx)))
            .into_any_element()
    }
}

fn crosshair() -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .text_color(axlauncher_ui::white())
        .child("+")
        .into_any_element()
}

fn hint(cx: &axlauncher_ui::App) -> AnyElement {
    div()
        .absolute()
        .bottom(px(48.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .px_3()
                .py_2()
                .rounded_lg()
                .bg(SurfaceLevels::current(cx).raised)
                .text_sm()
                .child(tr(cx, "seed-map.underground-3d.paused")),
        )
        .into_any_element()
}

impl Render for Fly {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.step();
        if self.loading.is_none() && self.failed.is_none() {
            self.pump(cx);
        }
        self.schedule(cx);
        v_flex()
            .id("underground-view")
            .absolute()
            .inset_0()
            .bg(cx.theme().background)
            .occlude()
            .child(self.toolbar(cx))
            .child(self.stage(cx))
    }
}
