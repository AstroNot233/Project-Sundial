// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{Inspector, Orbit};
use crate::i18n::tr;
use axlauncher_core::desktop::seed_map::{Layout, Part};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, Context, CursorStyle, IconName, IntoElement, Label, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, QuietTabs, ScrollEvent, ScrollableElement,
    Window, div, h_flex, img, px, secondary_button, square_icon_button, v_flex,
};

/// The layout tab explains heights the engine cannot place in the world.
fn height_note(layout: &Layout, cx: &axlauncher_ui::App) -> Option<AnyElement> {
    let insight = &layout.insight;
    let key = if insight.has_limit("relative_height") {
        "seed-map.details.relative-height"
    } else if insight.has_limit("height_placeholder") {
        "seed-map.details.height"
    } else {
        return None;
    };
    Some(
        Label::new(tr(cx, key))
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .into_any_element(),
    )
}

/// The preview renders at this many pixels per side, whatever its on-screen size.
const PREVIEW_PIXELS: f32 = super::projection::WIDTH as f32;
/// The original preview frame is 4:3; wider panels keep it at this width.
const PREVIEW_ASPECT: f32 = 4. / 3.;
const PREVIEW_MAX_WIDTH: f32 = 480.;
/// Pointer travel below this many pixels counts as a click rather than a drag.
const CLICK_SLOP: f32 = 4.;

impl Inspector {
    fn start(&mut self, event: &MouseDownEvent, _: &mut Window, _: &mut Context<'_, Self>) {
        self.drag = Some((event.position, self.orbit, event.button));
    }

    /// Primary drag orbits (or pans the plan view); secondary drag pans.
    fn rotate(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((start, orbit, button)) = self.drag else {
            self.hover_chest(event, cx);
            return;
        };
        if event.pressed_button != Some(button) {
            self.drag = None;
            return;
        }
        let delta = event.position - start;
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        if button == MouseButton::Right || self.orbit.plan {
            self.pan_from(orbit, [dx, dy]);
        } else {
            self.orbit.yaw = orbit.yaw + dx * 0.012;
            self.orbit.pitch = (orbit.pitch + dy * 0.012).clamp(-1.5, 1.56);
        }
        self.redraw(cx);
    }

    /// A click without a drag on a chest marker opens that container's loot.
    fn release(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((start, _, _)) = self.drag.take() else {
            return;
        };
        let moved = event.position - start;
        if f32::from(moved.x).hypot(f32::from(moved.y)) > CLICK_SLOP {
            return;
        }
        let bounds = self.preview.get();
        let ratio = PREVIEW_PIXELS / f32::from(bounds.size.width).max(1.);
        let local = event.position - bounds.origin;
        let at = [f32::from(local.x) * ratio, f32::from(local.y) * ratio];
        let hit = self
            .layout
            .as_ref()
            .and_then(|layout| super::projection::chest_at(layout, self.orbit, at));
        if let Some(id) = hit {
            self.open_container(id, window, cx);
        }
    }

    fn pan_from(&mut self, orbit: Orbit, [dx, dy]: [f32; 2]) {
        let ratio = PREVIEW_PIXELS / f32::from(self.preview.get().size.width).max(1.);
        let Some(layout) = &self.layout else {
            return;
        };
        self.orbit.pan = super::projection::panned(layout, orbit, [dx * ratio, dy * ratio]);
    }

    /// Records the preview's on-screen width so drags pan by the pointer distance.
    fn size_probe(&self) -> impl IntoElement + use<> {
        let preview = self.preview.clone();
        axlauncher_ui::canvas(move |bounds, _, _| preview.set(bounds), |_, (), _, _| {})
            .absolute()
            .size_full()
    }

    fn zoom(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let delta = event.delta.pixel_delta(window.rem_size()).y / window.rem_size();
        self.orbit.zoom = (self.orbit.zoom * 1.12_f32.powf(delta)).clamp(0.2, 40.);
        self.redraw(cx);
        cx.stop_propagation();
    }
    fn modes(&self, cx: &Context<'_, Self>) -> AnyElement {
        let tabs = QuietTabs::segmented("structure-modes")
            .tab(None, "3D")
            .tab(None, tr(cx, "seed-map.plan"))
            .selected_index(usize::from(self.orbit.plan))
            .on_change(cx.listener(|this, index, _, cx| {
                this.orbit.plan = *index == 1;
                this.redraw(cx);
            }));
        let fit = secondary_button("structure-fit", false, cx)
            .label(tr(cx, "seed-map.preview.fit"))
            .on_click(cx.listener(|this, _, _, cx| {
                let keep = (this.orbit.frames, this.orbit.chests, this.orbit.plan);
                this.orbit = Orbit::default();
                (this.orbit.frames, this.orbit.chests, this.orbit.plan) = keep;
                this.redraw(cx);
            }));
        h_flex()
            .justify_between()
            .child(tabs)
            .child(fit)
            .into_any_element()
    }
    /// Frames or real blocks, and the chest X-ray, as the original preview toolbar.
    fn preview_toggles(&self, layout: &Layout, cx: &Context<'_, Self>) -> AnyElement {
        let modes = (!layout.blocks.is_empty()).then(|| {
            QuietTabs::segmented("structure-render")
                .tab(None, tr(cx, "seed-map.preview.frames"))
                .tab(None, tr(cx, "seed-map.preview.blocks"))
                .selected_index(usize::from(!self.orbit.frames))
                .on_change(cx.listener(|this, index, _, cx| this.show_frames(*index == 0, cx)))
                .into_any_element()
        });
        let chests = layout.insight.containers().len();
        let xray = (chests > 0).then(|| self.xray_toggle(chests, cx));
        h_flex()
            .gap_2()
            .flex_wrap()
            .children(modes)
            .children(xray)
            .into_any_element()
    }

    fn xray_toggle(&self, chests: usize, cx: &Context<'_, Self>) -> AnyElement {
        let label = tr(cx, "seed-map.preview.chest-xray").replace("{count}", &chests.to_string());
        let button = if self.orbit.chests {
            axlauncher_ui::primary_button("structure-xray", false, cx)
        } else {
            secondary_button("structure-xray", false, cx)
        };
        button
            .label(label)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_xray(cx)))
            .into_any_element()
    }

    fn show_frames(&mut self, frames: bool, cx: &mut Context<'_, Self>) {
        self.orbit.frames = frames;
        self.redraw(cx);
    }

    fn toggle_xray(&mut self, cx: &mut Context<'_, Self>) {
        self.orbit.chests = !self.orbit.chests;
        self.hover = None;
        self.redraw(cx);
    }

    fn preview(&self, cx: &Context<'_, Self>) -> AnyElement {
        let frame = div()
            .id("structure-preview")
            .relative()
            .w_full()
            .max_w(px(PREVIEW_MAX_WIDTH))
            .aspect_ratio(PREVIEW_ASPECT)
            .flex_shrink_0()
            .rounded_lg()
            .bg(cx.theme().muted)
            .overflow_hidden()
            .cursor(CursorStyle::OpenHand)
            .on_scroll(cx.listener(Self::zoom))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::start))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::start))
            .on_mouse_move(cx.listener(Self::rotate))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _, _, _| this.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Right,
                cx.listener(|this, _, _, _| this.drag = None),
            )
            .child(self.size_probe())
            .on_hover(cx.listener(|this, over: &bool, _, cx| this.leave_preview(*over, cx)))
            .when_some(self.image.clone(), |view, image| {
                view.child(img(image).absolute().inset_0().size_full())
            })
            .children(self.hover_card(cx));
        h_flex()
            .w_full()
            .flex_shrink_0()
            .justify_center()
            .child(frame)
            .into_any_element()
    }

    fn leave_preview(&mut self, over: bool, cx: &mut Context<'_, Self>) {
        if !over && self.hover.take().is_some() {
            cx.notify();
        }
    }
    fn slice_controls(&self, layout: &Layout, cx: &Context<'_, Self>) -> AnyElement {
        let low = layout
            .parts
            .iter()
            .map(|p| p.min[1])
            .min()
            .unwrap_or_default();
        let high = layout
            .parts
            .iter()
            .map(|p| p.max[1])
            .max()
            .unwrap_or_default();
        let y = self.orbit.cut.unwrap_or(high);
        let steps = [
            (-1, IconName::Minus, "seed-map.lower"),
            (1, IconName::Plus, "seed-map.raise"),
        ]
        .map(|(step, icon, key)| self.step_button(icon, key, (y + step).clamp(low, high), cx));
        let overlay = secondary_button("structure-overlay", false, cx)
            .label(tr(
                cx,
                if self.overlay {
                    "seed-map.hide-plan"
                } else {
                    "seed-map.show-plan"
                },
            ))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(cx)));
        h_flex()
            .gap_1()
            .flex_wrap()
            .child(Label::new(format!("Y ≤ {y}")))
            .children(steps)
            .child(overlay)
            .into_any_element()
    }
    fn step_button(
        &self,
        icon: IconName,
        key: &'static str,
        y: i32,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        square_icon_button(key, icon, tr(cx, key), false, cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.orbit.cut = Some(y);
                this.redraw(cx);
            }))
            .into_any_element()
    }
    fn part(&self, index: usize, part: &Part, cx: &Context<'_, Self>) -> AnyElement {
        let selected = self.orbit.focus == Some(index);
        let [x, y, z] = part.min;
        let title = if part.portal {
            format!(
                "{} · {} / 12",
                tr(cx, "seed-map.portal"),
                part.eyes.map_or_else(|| "?".into(), |n| n.to_string())
            )
        } else {
            let variant = self
                .layout
                .as_ref()
                .and_then(|layout| layout.insight.variant());
            super::labels::piece(self.marker.kind, &part.name, variant.as_ref(), cx)
        };
        let hover = cx.theme().muted;
        v_flex()
            .id(("structure-part", index))
            .flex_shrink_0()
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .hover(move |r| r.bg(hover))
            .when(selected, |r| r.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_focus((!selected).then_some(index), cx);
            }))
            .child(Label::new(title).text_sm().truncate())
            .child(
                Label::new(format!("X {x}   Y {y}   Z {z}"))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            )
            .into_any_element()
    }
    /// The preview stays above the scrolling list so the wheel zooms it instead of scrolling.
    pub(super) fn body(&self, layout: &Layout, cx: &Context<'_, Self>) -> AnyElement {
        let mut content = v_flex()
            .gap_2()
            .id("structure-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar();
        let kind = if layout.blocks.is_empty() {
            "seed-map.piece-model"
        } else {
            "seed-map.block-model"
        };
        let mut top = v_flex().gap_2().flex_shrink_0();
        if layout.parts.is_empty() {
            content = content.child(Label::new(tr(cx, "seed-map.no-layout")).text_sm());
        } else {
            top = top
                .child(self.modes(cx))
                .child(self.preview_toggles(layout, cx))
                .child(self.preview(cx))
                .child(
                    Label::new(tr(cx, "seed-map.preview.controls"))
                        .text_xs()
                        .text_color(cx.theme().muted_foreground),
                )
                .child(self.slice_controls(layout, cx));
            content = content.child(
                Label::new(format!(
                    "{} · {} {}",
                    tr(cx, kind),
                    layout.parts.len(),
                    tr(cx, "seed-map.parts")
                ))
                .text_sm(),
            );
        }
        content = content.children(height_note(layout, cx));
        let mut parts = layout.parts.iter().enumerate().collect::<Vec<_>>();
        parts.sort_by_key(|(_, p)| !p.portal);
        let list = content.children(parts.into_iter().map(|(i, p)| self.part(i, p, cx)));
        let list = list
            .child(self.capabilities(layout, cx))
            .child(self.footer(&layout.insight, cx));
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(top)
            .child(list)
            .into_any_element()
    }
}
