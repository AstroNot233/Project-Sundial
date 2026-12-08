// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use gpui_kit::{
    base::{LogicalStyledExt, TestSupportExt as _},
    component::{Selectable, button::ButtonCustomVariant},
    prelude::FluentBuilder,
};

use crate::{
    ActiveTheme, AnyElement, App, Button, ButtonVariants, Div, ElementId, Hsla, Icon,
    InteractiveElement, Label, Palette, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, h_flex, rgb, rgba, tokens, tonal_button, v_flex,
};

/// Visual meaning of a non-interactive tag in a content row.
#[derive(Clone, Copy)]
pub enum TagKind {
    Primary,
    Neutral,
    Source,
    Snapshot,
    AprilFools,
    Count,
}

/// Renders metadata such as a content kind, provider, or count.
pub fn tag(
    id: impl Into<ElementId>,
    kind: TagKind,
    label: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let colors = Palette::current(cx).colors();
    let muted = cx.theme().muted_foreground;
    let (fill, text): (Hsla, Hsla) = match kind {
        TagKind::Primary => (
            rgb(colors.tag).into(),
            rgb(colors.icon_button_foreground).into(),
        ),
        TagKind::Neutral | TagKind::Source => (rgb(colors.tag).into(), muted),
        TagKind::Count => (
            cx.theme().secondary,
            rgb(colors.icon_button_foreground).into(),
        ),
        TagKind::Snapshot => (rgba(colors.amber_fill).into(), rgb(colors.amber).into()),
        TagKind::AprilFools => (rgba(colors.teal_fill).into(), rgb(colors.teal).into()),
    };
    let weight = match kind {
        TagKind::Snapshot | TagKind::AprilFools => tokens::SELECT_WEIGHT,
        _ => tokens::INPUT_WEIGHT,
    };
    let source = matches!(kind, TagKind::Source);
    h_flex()
        .id(id)
        .items_center()
        .justify_center()
        .h(tokens::TAG_HEIGHT)
        .min_w(tokens::TAG_HEIGHT)
        .px(tokens::TAG_INSET)
        .rounded(tokens::TAG_RADIUS)
        .bg(fill)
        .when(source, |tag| {
            tag.min_w(tokens::TAG_SOURCE_WIDTH)
                .px_0()
                .pb(tokens::TAG_SOURCE_BOTTOM_INSET)
        })
        .when(matches!(kind, TagKind::Primary | TagKind::Neutral), |tag| {
            tag.shadow(colors.tag_elevation())
        })
        .child(
            Label::new(label)
                .text_size(tokens::TAG_TEXT)
                .line_height(if source {
                    tokens::CHIP_COUNT_LINE
                } else {
                    tokens::TAG_HEIGHT
                })
                .text_color(text)
                .font_weight(weight)
                .when(matches!(kind, TagKind::Count), |label| {
                    label.font_family(tokens::TAG_COUNT_FONT_FAMILY)
                }),
        )
}

/// Builds a category filter that exposes its current selection to assistive technology.
pub fn category_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    count: u32,
    selected: bool,
    warning: bool,
    cx: &App,
) -> Button {
    let colors = Palette::current(cx).colors();
    let label = label.into();
    let (button, label_color, count_color, weight) = if selected {
        let accent = rgb(colors.accent_text).into();
        (
            tonal_button(id, false, cx).shadow(colors.selected_chip_elevation()),
            accent,
            accent,
            tokens::ACTION_WEIGHT,
        )
    } else {
        let count_color = if warning {
            rgb(colors.amber).into()
        } else {
            cx.theme().muted_foreground
        };
        (
            unselected_chip(id, cx),
            rgb(colors.icon_button_foreground).into(),
            count_color,
            tokens::INPUT_WEIGHT,
        )
    };
    button
        .h(tokens::SMALL_BUTTON_HEIGHT)
        .rounded(tokens::SMALL_BUTTON_RADIUS)
        .px(tokens::SELECT_START)
        .selected(selected)
        .toggled(selected)
        .accessibility_label(crate::SharedString::from(format!("{label}, {count}")))
        .child(
            h_flex()
                .flex_row_dir(cx)
                .items_center()
                .min_w_0()
                .gap(tokens::COMPACT_INLINE_GAP)
                .child(
                    div()
                        .min_w_0()
                        .text_ellipsis()
                        .text_size(tokens::SELECT_TEXT)
                        .line_height(tokens::SELECT_LINE)
                        .font_weight(weight)
                        .text_color(label_color)
                        .child(label),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(tokens::TAG_TEXT)
                        .line_height(tokens::CHIP_COUNT_LINE)
                        .font_weight(tokens::SELECT_WEIGHT)
                        .text_color(count_color)
                        .child(count.to_string()),
                ),
        )
}

/// An unselected chip has no fill until hovered.
fn unselected_chip(id: impl Into<ElementId>, cx: &App) -> Button {
    let colors = Palette::current(cx).colors();
    let hover = rgba(colors.icon_button_hover).into();
    let style = ButtonCustomVariant::new(cx)
        .foreground(rgb(colors.icon_button_foreground).into())
        .hover(hover)
        .active(hover);
    Button::new(id).custom(style)
}

/// Builds a square navigation item with a visible icon and caption.
pub fn navigation_tile(
    id: impl Into<ElementId>,
    icon: impl Into<Icon>,
    label: impl Into<SharedString>,
    selected: bool,
    cx: &App,
) -> Button {
    let colors = Palette::current(cx).colors();
    let label = label.into();
    let selected_bg = rgb(colors.nav_selected).into();
    let foreground = if selected {
        cx.theme().foreground
    } else {
        cx.theme().muted_foreground
    };
    let weight = if selected {
        tokens::SELECT_WEIGHT
    } else {
        tokens::INPUT_WEIGHT
    };
    let style = ButtonCustomVariant::new(cx)
        .foreground(foreground)
        .hover(rgba(colors.icon_button_hover).into())
        .active(selected_bg);
    Button::new(id)
        .custom(style)
        .selected(selected)
        .toggled(selected)
        .size(tokens::NAV_SIZE)
        .px_0()
        .rounded(tokens::NAV_RADIUS)
        .accessibility_label(label.clone())
        .tooltip(label.clone())
        .when(selected, |button| {
            button.shadow(colors.highlight_elevation())
        })
        .child(
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(tokens::NAV_GAP)
                .child(
                    Into::<Icon>::into(icon)
                        .size(tokens::NAV_ICON_SIZE)
                        .text_color(foreground),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_center()
                        .text_size(tokens::TAG_TEXT)
                        .line_height(tokens::NAV_LABEL_LINE)
                        .font_weight(weight)
                        .text_color(foreground)
                        .child(label),
                ),
        )
}

/// Vertical 72px navigation rail separating primary and footer tiles.
///
/// The rail draws no fill: it sits on the shell's chrome surface, which also
/// rounds the window's corners.
pub fn navigation_rail(
    id: impl Into<ElementId>,
    primary: impl IntoIterator<Item = AnyElement>,
    footer: impl IntoIterator<Item = AnyElement>,
) -> AnyElement {
    use crate::IntoElement as _;

    v_flex()
        .id(id)
        .test_support()
        .h_full()
        .w(tokens::SIDEBAR_WIDTH)
        .flex_shrink_0()
        .px(tokens::SIDEBAR_INSET_X)
        .pt(tokens::SIDEBAR_TOP)
        .pb(tokens::SIDEBAR_BOTTOM)
        .overflow_y_scroll()
        .child(
            v_flex()
                .w_full()
                .gap(tokens::SIDEBAR_GROUP_GAP)
                .children(primary),
        )
        .child(div().flex_1().min_h(tokens::SIDEBAR_SPACER_MIN))
        .child(
            v_flex()
                .w_full()
                .gap(tokens::SIDEBAR_GROUP_GAP)
                .children(footer),
        )
        .into_any_element()
}

/// Frames an icon-only group of edge navigation controls.
pub fn edge_tabs(cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    v_flex()
        .items_center()
        .gap_1()
        .p_1p5()
        .rounded_l(tokens::EDGE_TABS_RADIUS)
        .bg(rgba(colors.glass))
        .shadow(colors.edge_elevation())
}
