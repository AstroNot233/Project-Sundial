// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Ardot's minimal Home: the floating dock with playtime statistics and the
//! current instance's version block. Callers compose the slots.

use crate::{
    ActiveTheme, App, Div, FontWeight, IntoElement, Palette, ParentElement, SharedString, Styled,
    div, h_flex, px, rgb, rgba, tokens, v_flex,
};

const DOCK_HEIGHT: crate::Pixels = px(84.);
const DOCK_RADIUS: crate::Pixels = px(18.);
const DOCK_START: crate::Pixels = px(28.);
const DOCK_END: crate::Pixels = px(16.);
const DOCK_STAT_GAP: crate::Pixels = px(28.);
const DOCK_DIVIDER_HEIGHT: crate::Pixels = px(36.);
const DOCK_DARK: u32 = 0x323549E6;
const DOCK_LIGHT: u32 = 0xFFFFFFE6;
const STAT_VALUE_TEXT: crate::Pixels = px(32.);
const STAT_VALUE_LINE: crate::Pixels = px(34.);
const STAT_UNIT_TEXT: crate::Pixels = px(14.);
const STAT_UNIT_LINE: crate::Pixels = px(20.);
const STAT_GAP: crate::Pixels = px(5.);
const CAPTION_TEXT: crate::Pixels = px(12.);
const CAPTION_LINE: crate::Pixels = px(16.);
const WELL_SIZE: crate::Pixels = px(32.);
const WELL_RADIUS: crate::Pixels = px(9.);
const VERSION_TEXT: crate::Pixels = px(128.);
const VERSION_LINE: crate::Pixels = px(118.);
const VERSION_GAP: crate::Pixels = px(10.);
const VERSION_NAME_TEXT: crate::Pixels = px(15.);
const VERSION_NAME_LINE: crate::Pixels = px(20.);
const LOADER_MARK: crate::Pixels = px(20.);
const AVATAR_SIZE: crate::Pixels = px(44.);
const AVATAR_RADIUS: crate::Pixels = px(10.);
const ACCOUNT_GAP: crate::Pixels = px(10.);
const ACCOUNT_NAME_TEXT: crate::Pixels = px(14.);
const ACCOUNT_NAME_LINE: crate::Pixels = px(19.);
const DOCK_ACTIONS_GAP: crate::Pixels = px(16.);
const LOADER_TEXT: crate::Pixels = px(22.);
const LOADER_LINE: crate::Pixels = px(28.);
const LOADER_GAP: crate::Pixels = px(8.);

/// Builds the floating dock; the caller places it and fills its two groups.
pub fn home_dock(cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    let fill = match Palette::current(cx) {
        Palette::Dark => DOCK_DARK,
        Palette::Light => DOCK_LIGHT,
    };
    h_flex()
        .w_full()
        .h(DOCK_HEIGHT)
        .pl(DOCK_START)
        .pr(DOCK_END)
        .justify_between()
        .rounded(DOCK_RADIUS)
        .bg(rgba(fill))
        .shadow(colors.edge_elevation())
}

/// Builds the dock's statistics group with dividers between the statistics.
pub fn home_stats(stats: impl IntoIterator<Item = Div>, cx: &App) -> Div {
    let divider = rgba(Palette::current(cx).colors().menu_separator);
    let mut group = h_flex().gap(DOCK_STAT_GAP);
    for (index, stat) in stats.into_iter().enumerate() {
        if index > 0 {
            group = group.child(div().w_px().h(DOCK_DIVIDER_HEIGHT).bg(divider));
        }
        group = group.child(stat);
    }
    group
}

/// Builds the dock's end group that holds the account and the play action.
pub fn home_dock_actions() -> Div {
    h_flex().items_center().gap(DOCK_ACTIONS_GAP)
}

/// Builds the dock's account block: the avatar well beside the name and sign-in provider.
pub fn home_account(
    avatar: impl IntoElement,
    name: impl Into<SharedString>,
    provider: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let colors = Palette::current(cx).colors();
    h_flex()
        .gap(ACCOUNT_GAP)
        .child(
            h_flex()
                .size(AVATAR_SIZE)
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(AVATAR_RADIUS)
                .bg(rgb(colors.menu_picker_well))
                .child(avatar),
        )
        .child(
            v_flex()
                .gap_0p5()
                .child(
                    div()
                        .text_size(ACCOUNT_NAME_TEXT)
                        .line_height(ACCOUNT_NAME_LINE)
                        .font_weight(tokens::ACTION_WEIGHT)
                        .text_color(cx.theme().foreground)
                        .child(name.into()),
                )
                .child(caption_text(provider, cx.theme().muted_foreground)),
        )
}

/// Builds one statistic: a large value, its unit and a caption below.
pub fn home_stat(
    value: impl Into<SharedString>,
    unit: impl Into<SharedString>,
    caption: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let colors = Palette::current(cx).colors();
    v_flex()
        .gap_0p5()
        .child(
            h_flex()
                .items_end()
                .gap(STAT_GAP)
                .child(
                    div()
                        .text_size(STAT_VALUE_TEXT)
                        .line_height(STAT_VALUE_LINE)
                        .font_weight(FontWeight::BOLD)
                        .text_color(cx.theme().foreground)
                        .child(value.into()),
                )
                .child(
                    div()
                        .text_size(STAT_UNIT_TEXT)
                        .line_height(STAT_UNIT_LINE)
                        .font_weight(tokens::ACTION_WEIGHT)
                        .text_color(rgb(colors.icon_button_foreground))
                        .child(unit.into()),
                ),
        )
        .child(caption_text(caption, cx.theme().muted_foreground))
}

fn caption_text(text: impl Into<SharedString>, color: crate::Hsla) -> Div {
    div()
        .text_size(CAPTION_TEXT)
        .line_height(CAPTION_LINE)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(color)
        .child(text.into())
}

/// Builds the loader line under the large version; append it to the version block.
pub fn home_version_loader(kind: &str, name: impl Into<SharedString>, cx: &App) -> Div {
    let mark =
        crate::LoaderMark::for_kind(kind).map(|mark| crate::loader_mark(mark, LOADER_MARK, cx));
    h_flex().gap(LOADER_GAP).children(mark).child(
        div()
            .text_size(LOADER_TEXT)
            .line_height(LOADER_LINE)
            .font_weight(tokens::ACTION_WEIGHT)
            .text_color(cx.theme().foreground)
            .child(name.into()),
    )
}

/// Builds the version block: the current instance's header above its large version.
pub fn home_version_block(
    art: impl IntoElement,
    name: impl Into<SharedString>,
    caption: impl Into<SharedString>,
    version: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let colors = Palette::current(cx).colors();
    let well = h_flex()
        .size(WELL_SIZE)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(WELL_RADIUS)
        .bg(rgba(colors.glass))
        .shadow(colors.list_well_elevation())
        .child(art);
    let header = h_flex().gap(VERSION_GAP).child(well).child(
        v_flex()
            .child(
                div()
                    .text_size(VERSION_NAME_TEXT)
                    .line_height(VERSION_NAME_LINE)
                    .font_weight(tokens::ACTION_WEIGHT)
                    .text_color(cx.theme().foreground)
                    .child(name.into()),
            )
            .child(caption_text(
                caption,
                rgb(colors.icon_button_foreground).into(),
            )),
    );
    v_flex().items_start().gap(VERSION_GAP).child(header).child(
        div()
            .text_size(VERSION_TEXT)
            .line_height(VERSION_LINE)
            .font_weight(FontWeight::BOLD)
            .text_color(cx.theme().foreground)
            .child(version.into()),
    )
}

#[cfg(test)]
#[path = "../../../../tests/frontend/ui/src/shell/home.rs"]
mod tests;
