// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Quiet feedback for user-visible results and ongoing operations.

use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use gpui_kit::{
    base::{
        LayoutDirection, LogicalStyledExt as _, Progress as BaseProgress, ProgressIndicator,
        ProgressTrack, Transition, transition,
    },
    component::notification::Notification,
};

use crate::gpui::{
    Background, Bounds, IsZero as _, Point, Size, StyleRefinement, canvas, ease_in_out, fill,
    relative,
};
use crate::{
    ActiveTheme, AnyElement, App, ElementId, Hsla, IntoElement, NotificationType, Palette,
    ParentElement, Pixels, RenderOnce, SharedString, Styled, StyledExt as _, Window, px, rgb,
    tokens,
};

const INDETERMINATE_WIDTH: f32 = 0.38;
const INDETERMINATE_DURATION: Duration = Duration::from_millis(1350);

/// Progress percentages are provided on a 0–100 scale by the operation owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProgressState {
    Determinate(f32),
    Indeterminate,
    Success,
    Error(Option<f32>),
}

/// Accessible linear progress indicator supporting determinate and indeterminate runs.
#[derive(gpui_kit::IntoElement)]
pub struct QuietProgress {
    id: ElementId,
    label: SharedString,
    value: f32,
    loading: bool,
    color: Hsla,
    track: Hsla,
    style: StyleRefinement,
}

impl Styled for QuietProgress {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for QuietProgress {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let fill_color: Background = self.color.into();
        let reduce_motion = cx.reduce_motion();
        let rtl = LayoutDirection::global(cx).is_rtl();
        let radius = if cx.theme().radius.is_zero() {
            px(0.)
        } else {
            tokens::PROGRESS_HEIGHT / 2.
        };

        let indicator = if self.loading {
            render_indeterminate_bar(self.color, radius, reduce_motion, rtl)
        } else {
            let animated_value = transition(
                (self.id.clone(), "indicator"),
                self.value,
                Transition::new(cx.theme().motion_tokens().duration_normal)
                    .easing(cx.theme().motion_tokens().easing_move.clone()),
                window,
                cx,
            );
            ProgressIndicator::new()
                .absolute()
                .top_0()
                .h_full()
                .bg(fill_color)
                .rounded(radius)
                .inset_s(px(0.), cx)
                .w(relative((animated_value / 100.).clamp(0., 1.)))
                .into_any_element()
        };

        BaseProgress::new(self.id)
            .value(self.value)
            .indeterminate(self.loading)
            .accessibility_label(self.label)
            .w_full()
            .relative()
            .h(tokens::PROGRESS_HEIGHT)
            .rounded(radius)
            .overflow_hidden()
            .bg(self.track)
            .refine_style(&self.style)
            .child(
                ProgressTrack::new()
                    .absolute()
                    .size_full()
                    .bg(fill_color.opacity(0.2))
                    .rounded(radius),
            )
            .child(indicator)
    }
}

fn render_indeterminate_bar(
    color: Hsla,
    radius: Pixels,
    reduce_motion: bool,
    rtl: bool,
) -> AnyElement {
    canvas(
        move |bounds, window, _| {
            if reduce_motion {
                None
            } else {
                window.request_animation_frame();
                let _ = bounds;
                Some(current_indeterminate_phase())
            }
        },
        move |bounds, phase, window, _| {
            let (start, end) = phase.map_or((0.325, 0.325), indeterminate_span);
            let bar = indeterminate_bar_bounds(bounds, start, end, rtl);
            if bar.size.width > px(0.) {
                window.paint_quad(fill(bar, color).corner_radii(radius));
            }
        },
    )
    .absolute()
    .size_full()
    .into_any_element()
}

fn current_indeterminate_phase() -> f32 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let epoch = *EPOCH.get_or_init(Instant::now);
    indeterminate_phase(epoch.elapsed())
}

fn indeterminate_phase(elapsed: Duration) -> f32 {
    let cycle = INDETERMINATE_DURATION.as_nanos();
    let offset = elapsed.as_nanos() % cycle;
    offset as f32 / cycle as f32
}

fn indeterminate_bar_bounds(
    bounds: Bounds<Pixels>,
    start: f32,
    end_inset: f32,
    rtl: bool,
) -> Bounds<Pixels> {
    let (left_frac, right_inset) = if rtl {
        (end_inset, start)
    } else {
        (start, end_inset)
    };
    let span = (1. - left_frac - right_inset).clamp(0., 1.);
    let x = bounds.origin.x + bounds.size.width * left_frac;
    let width = bounds.size.width * span;
    Bounds::new(
        Point::new(x, bounds.origin.y),
        Size::new(width, bounds.size.height),
    )
}

fn indeterminate_span(delta: f32) -> (f32, f32) {
    let t = if delta.is_finite() {
        delta.clamp(0., 1.)
    } else {
        0.
    };
    let pos = -INDETERMINATE_WIDTH + (1. + INDETERMINATE_WIDTH) * ease_in_out(t);
    let start = pos.clamp(0., 1.);
    let head = (pos + INDETERMINATE_WIDTH).clamp(0., 1.);
    let end_inset = (1. - head).clamp(0., 1.);
    (start, end_inset)
}

/// Builds an accessible progress bar. Supply adjacent status text for completion
/// and failure. An unknown running total uses `Indeterminate`.
pub fn quiet_progress(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    state: ProgressState,
    cx: &App,
) -> QuietProgress {
    let (value, color) = match state {
        ProgressState::Determinate(value) => (value, cx.theme().primary),
        ProgressState::Indeterminate => (0., cx.theme().primary),
        ProgressState::Success => (100., rgb(tokens::PROGRESS_SUCCESS).into()),
        ProgressState::Error(value) => (value.unwrap_or(0.), rgb(tokens::PROGRESS_ERROR).into()),
    };
    let value = if value.is_finite() {
        value.clamp(0., 100.)
    } else {
        0.
    };
    let track: Hsla = rgb(Palette::current(cx).colors().progress_track).into();
    QuietProgress {
        id: id.into(),
        label: label.into(),
        value,
        loading: state == ProgressState::Indeterminate,
        color,
        track,
        style: StyleRefinement::default(),
    }
}

/// Builds a window-scoped toast. Errors remain until explicitly dismissed.
/// Use `.title`, `.action` or `.on_close` before pushing it with `WindowExt`.
pub fn quiet_toast(
    kind: NotificationType,
    message: impl Into<SharedString>,
    cx: &App,
) -> Notification {
    Notification::new()
        .message(message)
        .with_type(kind)
        .autohide(!matches!(kind, NotificationType::Error))
        .bg(crate::palette::overlay_surface(cx))
        .border_color(crate::palette::overlay_border(cx))
        .rounded(tokens::POPUP_RADIUS)
        .px(px(14.))
        .py(px(14.))
}

/// The notification dismisses itself before its secondary action runs.
pub fn quiet_toast_action(
    toast: Notification,
    id: &'static str,
    label: impl Into<SharedString>,
    action: impl Fn(&mut Window, &mut App) + 'static,
) -> Notification {
    let action = std::rc::Rc::new(action);
    let label = label.into();
    toast.action(move |_, _, cx| {
        let action = action.clone();
        crate::secondary_button(id, false, cx)
            .label(label.clone())
            .on_click(cx.listener(move |toast, _, window, cx| {
                toast.dismiss(window, cx);
                action(window, cx);
            }))
            .into_kit()
    })
}

#[cfg(test)]
#[path = "../../../tests/frontend/ui/src/feedback.rs"]
mod tests;
