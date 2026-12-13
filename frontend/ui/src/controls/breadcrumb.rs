// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Ardot's breadcrumb: quiet path items separated by chevrons.

use gpui_kit::{base::LogicalStyledExt, component::button::ButtonCustomVariant};

use crate::{
    ActiveTheme, AnyElement, App, Button, ButtonVariants, Div, ElementId, Icon, IconName,
    IntoElement, Palette, ParentElement, SharedString, Styled, h_flex, px, rgba,
};

const ITEM_HEIGHT: crate::Pixels = px(20.);
const ITEM_INSET: crate::Pixels = px(6.);
const ITEM_RADIUS: crate::Pixels = px(6.);
const ITEM_TEXT: crate::Pixels = px(12.);
const ITEM_LINE: crate::Pixels = px(16.);
const SEPARATOR_SIZE: crate::Pixels = px(14.);

/// Builds one path item; the `current` item shows the page the path ends at.
pub fn breadcrumb_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    current: bool,
    cx: &App,
) -> Button {
    let colors = Palette::current(cx).colors();
    let hover = rgba(colors.icon_button_hover).into();
    let foreground = if current {
        cx.theme().foreground
    } else {
        cx.theme().muted_foreground
    };
    let style = ButtonCustomVariant::new(cx)
        .foreground(foreground)
        .hover(hover)
        .active(hover);
    Button::new(id)
        .custom(style)
        .h(ITEM_HEIGHT)
        .ps(ITEM_INSET, cx)
        .pe(ITEM_INSET, cx)
        .rounded(ITEM_RADIUS)
        .text_size(ITEM_TEXT)
        .line_height(ITEM_LINE)
        .font_weight(crate::FontWeight::BOLD)
        .label(label)
        .toggled(current)
}

/// Lays out path items with chevron separators between them.
pub fn breadcrumb(items: impl IntoIterator<Item = Button>, cx: &App) -> Div {
    let muted = cx.theme().muted_foreground;
    let mut row = h_flex().items_center().gap_0p5();
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            row = row.child(
                Icon::new(IconName::ChevronRight)
                    .size(SEPARATOR_SIZE)
                    .text_color(muted)
                    .into_any_element(),
            );
        }
        row = row.child(AnyElement::from(item));
    }
    row
}
