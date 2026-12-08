// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Text and search input presentations for the launcher.

use gpui_kit::base::LogicalStyledExt;

use crate::{
    ActiveTheme, AnyElement, App, Entity, Icon, IconName, Input, InputState, IntoElement, Palette,
    ParentElement, Sizable, Styled, div, px, rgb, tokens,
};

/// Builds a recessed single-line field around an existing editor state.
pub fn text_input(state: &Entity<InputState>, disabled: bool, cx: &App) -> Input {
    let colors = Palette::current(cx).colors();
    let input = Styled::h(Input::new(state).disabled(disabled), tokens::CONTROL_HEIGHT)
        .ps(tokens::INPUT_START, cx)
        .pe(tokens::INPUT_END, cx)
        .gap(tokens::INPUT_GAP)
        .rounded(tokens::CONTROL_RADIUS)
        .text_size(tokens::CONTROL_TEXT)
        .line_height(tokens::CONTROL_LINE)
        .font_weight(tokens::INPUT_WEIGHT)
        .border_color(cx.theme().transparent);
    if disabled {
        input
    } else {
        input
            .bg(colors.recessed())
            .shadow(colors.recessed_elevation())
    }
}

/// Builds a search field with a leading search icon and the toolbar or compact height.
pub fn search_input(state: &Entity<InputState>, compact: bool, disabled: bool, cx: &App) -> Input {
    let (height, text, icon) = if compact {
        (
            tokens::COMPACT_BUTTON_HEIGHT,
            tokens::SELECT_TEXT,
            tokens::MENU_SEARCH_ICON_SIZE,
        )
    } else {
        (
            tokens::CONTROL_HEIGHT,
            tokens::CONTROL_TEXT,
            tokens::MENU_ICON_SIZE,
        )
    };
    Styled::h(text_input(state, disabled, cx), height)
        .text_size(text)
        .prefix(
            Icon::new(IconName::Search)
                .size(icon)
                .text_color(cx.theme().muted_foreground),
        )
}

/// Builds the recessed search field shared by choice popups.
pub(crate) fn menu_search_box(
    id: &'static str,
    state: &Entity<InputState>,
    cx: &App,
) -> AnyElement {
    let colors = crate::Palette::current(cx).colors();
    div()
        .w_full()
        .px(tokens::MENU_SEARCH_INSET)
        .pt(tokens::MENU_SEARCH_INSET)
        .pb(tokens::MENU_SEARCH_GAP)
        .child(
            Styled::h(
                Input::new(state)
                    .id(id)
                    .bordered(false)
                    .focus_bordered(false)
                    .small(),
                tokens::COMPACT_BUTTON_HEIGHT,
            )
            .ps(tokens::INPUT_START, cx)
            .pe(tokens::INPUT_END, cx)
            .py(px(0.))
            .gap(tokens::INPUT_GAP)
            .rounded(tokens::CONTROL_RADIUS)
            .text_size(tokens::SELECT_TEXT)
            .line_height(tokens::CONTROL_LINE)
            .font_weight(tokens::INPUT_WEIGHT)
            .bg(rgb(colors.menu_search_bg))
            .shadow(colors.menu_recessed_elevation())
            .prefix(
                Icon::new(IconName::Search)
                    .size(tokens::MENU_SEARCH_ICON_SIZE)
                    .text_color(rgb(colors.menu_section)),
            ),
        )
        .into_any_element()
}
