// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Group headers, section labels and column headers that sit between list rows.

use gpui_kit::{base::LogicalStyledExt, component::button::ButtonCustomVariant};

use super::{ListColumn, ListRowKind};
use crate::{
    ActiveTheme, App, Button, ButtonVariants, Div, ElementId, Icon, IconName, InteractiveElement,
    Palette, ParentElement, SharedString, Stateful, Styled, TagKind, div, h_flex, rgb, rgba, tag,
    tokens::{self, list},
};

/// Direction of the active sort column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListSort {
    Ascending,
    Descending,
}

/// Builds the band above a group of rows; the caller appends trailing actions.
pub fn list_group_header(id: impl Into<ElementId>, toggle: Button, cx: &App) -> Stateful<Div> {
    h_flex()
        .id(id)
        .w_full()
        .flex_shrink_0()
        .h(list::GROUP_HEIGHT)
        .pt(list::GROUP_TOP)
        .pl(list::GROUP_START - list::ACTION_GAP)
        .pr(list::GROUP_END)
        .justify_between()
        .bg(cx.theme().background)
        .child(toggle)
}

/// Builds the disclosure button with a group's name and member count.
pub fn list_group_toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    count: usize,
    expanded: bool,
    cx: &App,
) -> Button {
    let colors = Palette::current(cx).colors();
    let hover = rgba(colors.icon_button_hover).into();
    let label = label.into();
    let id = id.into();
    let chevron = if expanded {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    };
    let style = ButtonCustomVariant::new(cx)
        .foreground(cx.theme().foreground)
        .hover(hover)
        .active(hover);
    Button::new(id.clone())
        .custom(style)
        .h(list::GROUP_ACTION)
        .ps(list::ACTION_GAP, cx)
        .pe(list::ACTION_GAP, cx)
        .rounded(list::ACTION_RADIUS)
        .toggled(expanded)
        .accessibility_label(SharedString::from(format!("{label}, {count}")))
        .child(
            h_flex()
                .gap(list::GROUP_GAP)
                .child(
                    Icon::new(chevron)
                        .size(list::GROUP_CHEVRON)
                        .text_color(rgb(colors.icon_button_foreground)),
                )
                .child(
                    div()
                        .text_size(list::TITLE_TEXT)
                        .line_height(list::TITLE_LINE)
                        .font_weight(tokens::ACTION_WEIGHT)
                        .child(label),
                )
                .child(tag((id, "count"), TagKind::Count, count.to_string(), cx)),
        )
}

/// Builds the caption and rule that introduce rows outside every group.
pub fn list_section_label(label: impl Into<SharedString>, cx: &App) -> Div {
    let colors = Palette::current(cx).list_colors();
    h_flex()
        .w_full()
        .flex_shrink_0()
        .h(list::SECTION_HEIGHT)
        .pt(list::SECTION_TOP)
        .pb(list::SECTION_BOTTOM)
        .pl(list::SECTION_START)
        .pr(list::GROUP_END)
        .gap(list::SECTION_GAP)
        .child(
            div()
                .flex_shrink_0()
                .text_size(list::META_TEXT)
                .line_height(list::META_LINE)
                .font_weight(tokens::SELECT_WEIGHT)
                .text_color(cx.theme().muted_foreground)
                .child(label.into()),
        )
        .child(div().flex_1().h_px().bg(rgba(colors.section_rule)))
}

/// Builds a column header row whose columns line up with rows of `kind`.
pub fn list_header(kind: ListRowKind, cx: &App) -> Div {
    let colors = Palette::current(cx).list_colors();
    let header = h_flex()
        .w_full()
        .flex_shrink_0()
        .h(list::HEADER_HEIGHT)
        .border_b_1()
        .border_color(rgba(colors.rule))
        .bg(cx.theme().background);
    match kind {
        ListRowKind::Instance => header.px(list::INSTANCE_INSET).gap(list::INSTANCE_GAP),
        ListRowKind::Content | ListRowKind::Resource => header
            .pl(list::CONTENT_START)
            .pr(list::CONTENT_END)
            .gap(list::CONTENT_GAP),
    }
}

/// Builds a column caption; the active sort column carries the accent and an arrow.
pub fn list_header_cell(
    kind: ListRowKind,
    column: ListColumn,
    label: impl Into<SharedString>,
    sort: Option<ListSort>,
    cx: &App,
) -> Div {
    let colors = Palette::current(cx).colors();
    let color = if sort.is_some() {
        rgb(colors.accent_text).into()
    } else {
        cx.theme().muted_foreground
    };
    column.sized(
        kind,
        h_flex()
            .gap(list::ACTION_GAP)
            .text_size(list::HEADER_TEXT)
            .line_height(list::HEADER_LINE)
            .font_weight(list::HEADER_WEIGHT)
            .text_color(color)
            .child(div().min_w_0().truncate().child(label.into()))
            .children(sort.map(|sort| {
                Icon::new(match sort {
                    ListSort::Ascending => IconName::ArrowUp,
                    ListSort::Descending => IconName::ArrowDown,
                })
                .size(list::HEADER_SORT_ICON)
                .text_color(color)
            })),
    )
}
