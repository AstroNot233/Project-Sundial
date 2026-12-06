// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Quiet feedback for user-visible results and ongoing operations.

use std::time::Duration;

use gpui_kit::{
    base::{
        LayoutDirection, LogicalStyledExt as _, Progress as BaseProgress, ProgressIndicator,
        ProgressTrack, Transition, transition,
    },
    component::notification::Notification,
};

use crate::gpui::{
    Animation, AnimationExt as _, Background, IsZero as _, StyleRefinement, ease_in_out, relative,
};
use crate::{
    ActiveTheme, App, ElementId, Hsla, IntoElement, NotificationType, Palette, ParentElement,
    RenderOnce, SharedString, Styled, StyledExt as _, Window, overlays, px, rgb, tokens,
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
        let fill: Background = self.color.into();
        let reduce_motion = cx.reduce_motion();
        let rtl = LayoutDirection::global(cx).is_rtl();
        let radius = if cx.theme().radius.is_zero() {
            px(0.)
        } else {
            tokens::PROGRESS_HEIGHT / 2.
        };
        let animated_value = transition(
            (self.id.clone(), "indicator"),
            self.value,
            Transition::new(cx.theme().motion_tokens().duration_normal)
                .easing(cx.theme().motion_tokens().easing_move.clone()),
            window,
            cx,
        );

        let indicator = render_indicator(
            self.loading,
            reduce_motion,
            rtl,
            animated_value,
            fill,
            radius,
            cx,
        );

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
                    .bg(fill.opacity(0.2))
                    .rounded(radius),
            )
            .child(indicator)
    }
}

fn render_indicator(
    loading: bool,
    reduce_motion: bool,
    rtl: bool,
    animated_value: f32,
    fill: Background,
    radius: crate::Pixels,
    cx: &App,
) -> crate::AnyElement {
    let base = ProgressIndicator::new()
        .absolute()
        .top_0()
        .h_full()
        .bg(fill)
        .rounded(radius);

    if loading && !reduce_motion {
        return base
            .with_animation(
                "progress-loading",
                Animation::new(INDETERMINATE_DURATION).repeat(),
                move |this, delta| apply_indeterminate_span(this, delta, rtl),
            )
            .into_any_element();
    }
    if loading {
        return base
            .left(relative(0.325))
            .right(relative(0.325))
            .into_any_element();
    }
    base.inset_s(px(0.), cx)
        .w(relative((animated_value / 100.).clamp(0., 1.)))
        .into_any_element()
}

fn apply_indeterminate_span(
    indicator: ProgressIndicator,
    delta: f32,
    rtl: bool,
) -> ProgressIndicator {
    let (start, end) = indeterminate_span(delta);
    if rtl {
        indicator.right(relative(start)).left(relative(end))
    } else {
        indicator.left(relative(start)).right(relative(end))
    }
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
        .bg(overlays::surface(cx))
        .border_color(overlays::overlay_border(cx))
        .rounded(tokens::POPUP_RADIUS)
        .px(px(14.))
        .py(px(14.))
}

#[cfg(test)]
#[path = "../../../tests/frontend/ui/src/feedback.rs"]
mod tests;
