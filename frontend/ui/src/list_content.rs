// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Labels, badges and metadata for list rows.

use crate::{
    ActiveTheme, App, Div, Icon, IntoElement, ListColumn, ListRowKind, Palette, ParentElement,
    SharedString, Styled, div, h_flex, rgb,
    tokens::{self, list},
    v_flex,
};

/// Builds a truncated row title; a `dimmed` title marks disabled content.
pub fn list_title(kind: ListRowKind, text: impl Into<SharedString>, dimmed: bool, cx: &App) -> Div {
    let (size, line) = match kind {
        ListRowKind::Content => (list::TITLE_TEXT, list::TITLE_LINE),
        ListRowKind::Instance => (list::TITLE_LARGE_TEXT, list::TITLE_LARGE_LINE),
        ListRowKind::Resource => (list::TITLE_LARGE_TEXT, list::RESOURCE_TITLE_LINE),
    };
    let color = if dimmed {
        cx.theme().muted_foreground
    } else {
        cx.theme().foreground
    };
    let gap = match kind {
        ListRowKind::Resource => list::RESOURCE_TAG_GAP,
        ListRowKind::Instance | ListRowKind::Content => list::TITLE_GAP,
    };
    h_flex().min_w_0().gap(gap).child(
        div()
            .min_w_0()
            .truncate()
            .text_size(size)
            .line_height(line)
            .font_weight(tokens::ACTION_WEIGHT)
            .text_color(color)
            .child(text.into()),
    )
}

/// Builds a line of secondary metadata items separated by the design gap.
pub fn list_meta_line() -> Div {
    h_flex().min_w_0().gap(list::META_GROUP_GAP)
}

/// Builds the wider-spaced line of resource statistics.
pub fn list_stat_line() -> Div {
    h_flex().flex_shrink_0().gap(list::STAT_GROUP_GAP)
}

/// Builds one metadata item, optionally led by a small icon.
pub fn list_meta(icon: Option<Icon>, text: impl Into<SharedString>, cx: &App) -> Div {
    let muted = cx.theme().muted_foreground;
    h_flex()
        .min_w_0()
        .gap(list::META_GAP)
        .children(icon.map(|icon| icon.size(list::META_ICON).text_color(muted)))
        .child(meta_text(text, muted))
}

fn meta_text(text: impl Into<SharedString>, color: crate::Hsla) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(list::META_TEXT)
        .line_height(list::META_LINE)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(color)
        .child(text.into())
}

/// Builds a resource description line under the title.
pub fn list_description(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .w_full()
        .min_w_0()
        .truncate()
        .text_size(list::VALUE_TEXT)
        .line_height(list::VALUE_LINE)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Builds a download or update statistic with an emphasized value.
pub fn list_stat(
    icon: impl Into<Icon>,
    value: impl Into<SharedString>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let colors = Palette::current(cx).colors();
    let muted = cx.theme().muted_foreground;
    h_flex()
        .flex_shrink_0()
        .gap(list::META_GAP)
        .child(icon.into().size(list::VALUE_TEXT).text_color(muted))
        .child(
            meta_text(value, rgb(colors.icon_button_foreground).into())
                .font_weight(tokens::ACTION_WEIGHT),
        )
        .child(meta_text(label, muted))
}

/// Builds the version column: an emphasized value above its file name.
pub fn list_version(
    value: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    dimmed: bool,
    cx: &App,
) -> Div {
    let value_color = if dimmed {
        cx.theme().muted_foreground
    } else {
        cx.theme().foreground
    };
    ListColumn::Version.sized(
        ListRowKind::Content,
        v_flex()
            .gap(list::CONTENT_TITLE_GAP)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(list::VALUE_TEXT)
                    .line_height(list::VALUE_LINE)
                    .font_weight(tokens::SELECT_WEIGHT)
                    .text_color(value_color)
                    .child(value.into()),
            )
            .child(meta_text(detail, cx.theme().muted_foreground)),
    )
}

/// Builds the loader column with its mark and name.
///
/// `kind` is the stored loader kind; loaders without a drawn mark get a neutral glyph.
pub fn list_loader(kind: &str, name: impl Into<SharedString>, cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    let mark = match crate::LoaderMark::for_kind(kind) {
        Some(mark) => crate::loader_mark(mark, list::LABEL_ICON, cx).into_any_element(),
        None => Icon::new(crate::DesignIcon::Layers)
            .size(list::LABEL_ICON)
            .text_color(cx.theme().muted_foreground)
            .into_any_element(),
    };
    ListColumn::Loader.sized(
        ListRowKind::Instance,
        h_flex().gap(list::LABEL_GAP).child(mark).child(
            div()
                .min_w_0()
                .truncate()
                .text_size(list::VALUE_TEXT)
                .line_height(list::VALUE_LINE)
                .font_weight(tokens::INPUT_WEIGHT)
                .text_color(rgb(colors.icon_button_foreground))
                .child(name.into()),
        ),
    )
}

/// Builds the monospaced game version column; callers may append a kind tag.
pub fn list_game_version(version: impl Into<SharedString>, cx: &App) -> Div {
    ListColumn::GameVersion.sized(
        ListRowKind::Instance,
        h_flex().gap_2().child(
            div()
                .min_w_0()
                .truncate()
                .font_family(tokens::TAG_COUNT_FONT_FAMILY)
                .text_size(list::VALUE_TEXT)
                .line_height(list::VALUE_LINE)
                .font_weight(tokens::INPUT_WEIGHT)
                .text_color(cx.theme().foreground)
                .child(version.into()),
        ),
    )
}

/// Builds the small inline badge that marks a disabled or dependency entry.
pub fn list_badge(label: impl Into<SharedString>, cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    h_flex()
        .flex_shrink_0()
        .h(list::BADGE_HEIGHT)
        .px(list::BADGE_INSET)
        .rounded(tokens::TAG_RADIUS)
        .bg(rgb(colors.tag))
        .shadow(colors.tag_elevation())
        .text_size(list::BADGE_TEXT)
        .line_height(list::BADGE_HEIGHT)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(cx.theme().muted_foreground)
        .child(label.into())
}
