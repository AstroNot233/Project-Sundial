// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Quiet feedback for user-visible results and ongoing operations.

use gpui_kit::component::notification::Notification;

use crate::{
    ActiveTheme, App, ElementId, Hsla, NotificationType, Palette, Progress, SharedString, Sizable,
    Styled, overlays, px, rgb, tokens,
};

/// Progress percentages are provided on a 0–100 scale by the operation owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProgressState {
    Determinate(f32),
    Indeterminate,
    Success,
    Error(Option<f32>),
}

/// Builds an accessible progress bar. Supply adjacent status text for completion
/// and failure. An unknown running total uses `Indeterminate`.
pub fn quiet_progress(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    state: ProgressState,
    cx: &App,
) -> Progress {
    let (value, color) = match state {
        ProgressState::Determinate(value) => (value, cx.theme().primary),
        ProgressState::Indeterminate => (0., cx.theme().primary),
        ProgressState::Success => (100., rgb(tokens::PROGRESS_SUCCESS).into()),
        ProgressState::Error(value) => (value.unwrap_or(0.), rgb(tokens::PROGRESS_ERROR).into()),
    };
    let value = if value.is_finite() { value } else { 0. };
    let track: Hsla = rgb(Palette::current(cx).colors().progress_track).into();
    Progress::new(id)
        .with_size(tokens::PROGRESS_HEIGHT)
        .accessibility_label(label)
        .value(value)
        .loading(state == ProgressState::Indeterminate)
        .color(color)
        .bg(track)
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
