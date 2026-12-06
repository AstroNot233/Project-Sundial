// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The Ardot window shell: a client-drawn title bar on the chrome surface.
//!
//! GPUI Kit's `TitleBar` owns the platform behavior: it leaves room for the
//! macOS traffic lights, draws caption buttons that Windows hit-tests natively,
//! and on Linux draws its own controls only when the compositor grants client
//! decorations. Under server decorations the window manager's bar stays the
//! window's only set of controls.

use std::sync::{Arc, LazyLock};

use gpui_kit::StyledImage as _;
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::FluentBuilder;

use crate::{
    ActiveTheme, App, Image, ImageFormat, IntoElement, ParentElement, SharedString, Styled,
    WindowOptions, div, h_flex, img, px,
};

const TITLE_BAR_HEIGHT: crate::Pixels = px(44.);
const TITLE_BAR_START: crate::Pixels = px(18.);
const BRAND_GAP: crate::Pixels = px(10.);
const BRAND_MARK_WIDTH: crate::Pixels = px(31.);
const BRAND_MARK_HEIGHT: crate::Pixels = px(22.);
const BRAND_TEXT: crate::Pixels = px(17.);
const BRAND_LINE: crate::Pixels = px(22.);

static BRAND_MARK: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../../packaging/icons/axolotl-launcher.png").to_vec(),
    ))
});

/// Adds the title bar options to `options` so the shell draws its own bar.
///
/// `title` stays the window's name for the task bar and window switchers.
/// Linux asks for client decorations; a compositor that refuses keeps its own
/// decorations, and the shell then omits its window controls.
pub fn shell_window_options(
    title: impl Into<SharedString>,
    options: WindowOptions,
) -> WindowOptions {
    let shell = TitleBar::window_options();
    WindowOptions {
        titlebar: shell.titlebar.map(|titlebar| crate::TitlebarOptions {
            title: Some(title.into()),
            ..titlebar
        }),
        app_owns_titlebar_drag: shell.app_owns_titlebar_drag,
        window_decorations: client_decorations(),
        ..options
    }
}

/// Linux is the only platform where an application chooses its decorations.
fn client_decorations() -> Option<crate::WindowDecorations> {
    cfg!(target_os = "linux").then_some(crate::WindowDecorations::Client)
}

/// Builds the 44px title bar with the brand mark and name.
pub fn shell_title_bar(brand: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    TitleBar::new()
        .h(TITLE_BAR_HEIGHT)
        .bg(cx.theme().title_bar)
        .border_b_0()
        // macOS keeps Kit's inset for the traffic lights.
        .when(!cfg!(target_os = "macos"), |bar| bar.pl(TITLE_BAR_START))
        .child(
            h_flex()
                .gap(BRAND_GAP)
                .child(
                    img(BRAND_MARK.clone())
                        .w(BRAND_MARK_WIDTH)
                        .h(BRAND_MARK_HEIGHT)
                        .object_fit(crate::ObjectFit::Contain),
                )
                .child(
                    div()
                        .text_size(BRAND_TEXT)
                        .line_height(BRAND_LINE)
                        .font_weight(crate::FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(brand.into()),
                ),
        )
}

#[cfg(test)]
#[path = "../../../tests/frontend/ui/src/shell.rs"]
mod tests;
