// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! A fixed slot for a project icon in search results.

use axlauncher_content_render::ContentImages;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{ActiveTheme, App, Icon, IconName, IntoElement, ObjectFit, Window, div, img};

pub(super) fn project_icon(
    url: Option<&str>,
    images: &ContentImages,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let icon = url.and_then(|url| images.load(url, window, cx));
    let content = match icon {
        Some(image) => img(image)
            .id("catalog-project-icon")
            .size_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => Icon::new(IconName::File)
            .size_4()
            .text_color(cx.theme().muted_foreground)
            .into_any_element(),
    };
    div()
        .size_10()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .overflow_hidden()
        .bg(cx.theme().muted)
        .child(content)
}
