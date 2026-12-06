// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Ardot toolbar surfaces that hold a page's search, filters and actions.

use crate::{BoxShadow, Div, Palette, Styled, div, point, px, rgb, rgba, v_flex};

/// Height of the hairline divider between toolbar control groups.
const DIVIDER_HEIGHT: crate::Pixels = px(16.);
const RAISED_TOP: crate::Pixels = px(16.);
const RAISED_BOTTOM: crate::Pixels = px(14.);
const RAISED_INSET: crate::Pixels = px(28.);
const DETAIL_TOP: crate::Pixels = px(14.);
const DETAIL_BOTTOM: crate::Pixels = px(12.);
const DETAIL_START: crate::Pixels = px(20.);
const DETAIL_END: crate::Pixels = px(24.);
const ROW_GAP: crate::Pixels = px(12.);
const HEADER_INSET: crate::Pixels = px(24.);
const HEADER_GAP: crate::Pixels = px(14.);
const HEADER_TITLE_TEXT: crate::Pixels = px(20.);
const HEADER_TITLE_LINE: crate::Pixels = px(26.);
const HEADER_META_GAP: crate::Pixels = px(14.);

/// Builds the raised band at the top of a library or catalog page.
pub fn toolbar_surface(cx: &crate::App) -> Div {
    let colors = Palette::current(cx).colors();
    v_flex()
        .w_full()
        .flex_shrink_0()
        .gap(ROW_GAP)
        .pt(RAISED_TOP)
        .pb(RAISED_BOTTOM)
        .px(RAISED_INSET)
        .bg(rgb(colors.toolbar))
        .shadow(colors.highlight_elevation())
}

/// Builds the flat band that carries an instance detail page's content tools.
pub fn detail_toolbar_surface(cx: &crate::App) -> Div {
    let colors = Palette::current(cx).colors();
    v_flex()
        .w_full()
        .flex_shrink_0()
        .gap(ROW_GAP)
        .pt(DETAIL_TOP)
        .pb(DETAIL_BOTTOM)
        .pl(DETAIL_START)
        .pr(DETAIL_END)
        .bg(crate::ActiveTheme::theme(cx).background)
        .shadow(vec![BoxShadow {
            color: rgba(colors.menu_separator).into(),
            offset: point(px(0.), px(-1.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        }])
}

/// Builds the band above an instance detail page; its folder tabs sit flush at the bottom.
pub fn detail_header_surface(cx: &crate::App) -> Div {
    let colors = Palette::current(cx).colors();
    v_flex()
        .w_full()
        .flex_shrink_0()
        .gap(HEADER_GAP)
        .pt(RAISED_TOP)
        .px(HEADER_INSET)
        .bg(rgb(colors.toolbar))
        .shadow(colors.highlight_elevation())
}

/// Builds the detail header's title above its line of metadata items.
pub fn detail_header_title(
    title: impl Into<crate::SharedString>,
    meta: impl IntoIterator<Item = Div>,
    cx: &crate::App,
) -> Div {
    use crate::ParentElement as _;
    v_flex()
        .min_w_0()
        .gap_1p5()
        .child(
            div()
                .truncate()
                .text_size(HEADER_TITLE_TEXT)
                .line_height(HEADER_TITLE_LINE)
                .font_weight(crate::tokens::ACTION_WEIGHT)
                .text_color(crate::ActiveTheme::theme(cx).foreground)
                .child(title.into()),
        )
        .child(crate::h_flex().gap(HEADER_META_GAP).children(meta))
}

/// Builds the hairline that separates groups of toolbar controls.
pub fn toolbar_divider(cx: &crate::App) -> Div {
    div()
        .w_px()
        .h(DIVIDER_HEIGHT)
        .flex_shrink_0()
        .bg(rgba(Palette::current(cx).colors().menu_separator))
}
