// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Project icons in the catalog rows and the install list.

use axlauncher_content_render::ContentImages;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, DesignIcon, Icon, IntoElement, ListRowKind, ObjectFit, Window,
    img, list_art,
};

pub(super) fn project_icon(
    url: Option<&str>,
    images: &ContentImages,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    list_art(ListRowKind::Resource, cx).child(icon_image(url, images, window, cx))
}

/// The loaded icon filling its well, or a package glyph until it arrives.
pub(super) fn icon_image(
    url: Option<&str>,
    images: &ContentImages,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    match url.and_then(|url| images.load(url, window, cx)) {
        Some(image) => img(image)
            .size_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => Icon::new(DesignIcon::Package)
            .size_4()
            .text_color(cx.theme().muted_foreground)
            .into_any_element(),
    }
}
