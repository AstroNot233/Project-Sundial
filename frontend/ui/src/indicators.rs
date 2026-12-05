// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use gpui_kit::{
    component::{Selectable, button::ButtonCustomVariant},
    prelude::FluentBuilder,
};

use crate::{
    ActiveTheme, App, Button, ButtonVariants, Div, ElementId, Hsla, Icon, InteractiveElement,
    Label, Palette, ParentElement, SharedString, Stateful, Styled, h_flex, rgb, rgba, tokens,
    tonal_button, v_flex,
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
    h_flex()
        .id(id)
        .items_center()
        .justify_center()
        .h(tokens::TAG_HEIGHT)
        .min_w(tokens::TAG_HEIGHT)
        .px(tokens::TAG_INSET)
        .rounded(tokens::TAG_RADIUS)
        .bg(fill)
        .child(
            Label::new(label)
                .text_size(tokens::TAG_TEXT)
                .text_color(text)
                .font_weight(tokens::INPUT_WEIGHT),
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
    let (button, count_color) = if selected {
        (tonal_button(id, false, cx), rgb(colors.accent_text).into())
    } else {
        let count_color = if warning {
            rgb(colors.amber).into()
        } else {
            cx.theme().muted_foreground
        };
        (crate::secondary_button(id, false, cx), count_color)
    };
    button
        .h(tokens::SELECT_HEIGHT)
        .px(tokens::SELECT_START)
        .selected(selected)
        .toggled(selected)
        .accessibility_label(crate::SharedString::from(format!("{label}, {count}")))
        .label(label)
        .child(
            Label::new(count.to_string())
                .text_size(tokens::TAG_TEXT)
                .text_color(count_color)
                .font_weight(tokens::SELECT_WEIGHT),
        )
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
    let icon_foreground = if selected {
        rgb(colors.accent_text).into()
    } else {
        foreground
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
        .px_1()
        .rounded(tokens::NAV_RADIUS)
        .accessibility_label(label.clone())
        .tooltip(label.clone())
        .when(selected, |button| {
            button.shadow(colors.secondary_elevation())
        })
        .child(
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_1()
                .child(Into::<Icon>::into(icon).text_color(icon_foreground))
                .child(
                    Label::new(label)
                        .text_size(tokens::TAG_TEXT)
                        .text_color(foreground),
                ),
        )
}

/// Frames an icon-only group of edge navigation controls.
pub fn edge_tabs(cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    v_flex()
        .items_center()
        .gap_1()
        .p_1p5()
        .rounded(tokens::NAV_RADIUS)
        .bg(rgba(colors.glass))
        .shadow(colors.glass_elevation())
}
