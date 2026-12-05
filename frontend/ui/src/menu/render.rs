// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Rendering helpers for Quiet menu entries and states.

use gpui_kit::{accesskit::Toggled, base::TestSupportExt, prelude::FluentBuilder};

use crate::{
    ActiveTheme, AnyElement, App, Context, ElementId, FontWeight, Hsla, Icon, IconName,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, div, h_flex, px, rgb, rgba, tokens,
};

use super::{MenuEntry, QuietMenu, QuietMenuItem};

struct ItemAppearance {
    bg: Option<Hsla>,
    text: Hsla,
    icon: Hsla,
    weight: FontWeight,
}

pub(super) fn render_entry(
    menu: &QuietMenu,
    index: usize,
    entry: &MenuEntry,
    cx: &mut Context<'_, QuietMenu>,
) -> AnyElement {
    let colors = crate::Palette::current(cx).colors();
    match entry {
        MenuEntry::Section(label) => render_section(label.clone(), colors),
        MenuEntry::Separator => render_separator(colors),
        MenuEntry::Item(item) => {
            let highlighted = menu.highlighted_index == Some(index);
            render_item(index, item, highlighted, colors, cx)
        }
    }
}

fn render_item(
    index: usize,
    item: &QuietMenuItem,
    highlighted: bool,
    colors: &'static tokens::Colors,
    cx: &mut Context<'_, QuietMenu>,
) -> AnyElement {
    let checked = item.checked == Some(true);
    let appearance = item_appearance(item, checked, highlighted, colors, cx);
    let item_id = item.id.clone().unwrap_or(ElementId::Integer(index as u64));

    let mut row = h_flex()
        .id(item_id)
        .test_support()
        .role(Role::MenuItem)
        .aria_label(item.label.clone())
        .aria_selected(highlighted)
        .when_some(item.checked, |row, state| {
            row.aria_toggled(if state { Toggled::True } else { Toggled::False })
        })
        .w_full()
        .h(tokens::MENU_ITEM_HEIGHT)
        .px(tokens::MENU_ITEM_INSET)
        .rounded(tokens::MENU_ITEM_RADIUS)
        .items_center()
        .justify_between()
        .gap(tokens::MENU_ITEM_INSET)
        .when_some(appearance.bg, |row, bg| row.bg(bg));

    row = if item.is_interactive() {
        row.cursor_pointer()
            .on_hover(cx.listener(move |menu, hovered, window, cx| {
                menu.handle_item_hover(index, *hovered, window, cx);
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |menu, _, window, cx| {
                menu.activate(index, window, cx);
            }))
    } else {
        row.cursor_default()
    };

    row.child(item_content(item, &appearance))
        .when(checked, |row| {
            row.child(
                Icon::new(IconName::Check)
                    .size(tokens::MENU_CHECK_SIZE)
                    .text_color(rgb(colors.menu_accent)),
            )
        })
        .into_any_element()
}

fn item_appearance(
    item: &QuietMenuItem,
    checked: bool,
    highlighted: bool,
    colors: &'static tokens::Colors,
    cx: &App,
) -> ItemAppearance {
    if item.disabled {
        let muted = cx.theme().muted_foreground.opacity(0.55);
        return ItemAppearance {
            bg: None,
            text: muted,
            icon: muted,
            weight: tokens::INPUT_WEIGHT,
        };
    }
    if checked {
        let accent: Hsla = rgb(colors.menu_accent).into();
        return ItemAppearance {
            bg: Some(rgb(colors.menu_selected_bg).into()),
            text: accent,
            icon: accent,
            weight: FontWeight::BOLD,
        };
    }
    let hover_bg = highlighted.then(|| rgba(colors.menu_hover).into());
    if item.danger {
        let danger: Hsla = rgb(colors.menu_danger).into();
        return ItemAppearance {
            bg: hover_bg,
            text: danger,
            icon: danger,
            weight: tokens::INPUT_WEIGHT,
        };
    }
    ItemAppearance {
        bg: hover_bg,
        text: cx.theme().foreground,
        icon: rgb(colors.icon_button_foreground).into(),
        weight: tokens::INPUT_WEIGHT,
    }
}

fn item_content(item: &QuietMenuItem, appearance: &ItemAppearance) -> AnyElement {
    h_flex()
        .min_w_0()
        .flex_1()
        .items_center()
        .gap(tokens::MENU_ITEM_INSET)
        .when_some(item.icon.clone(), |group, icon| {
            group.child(
                icon.size(tokens::MENU_ICON_SIZE)
                    .text_color(appearance.icon),
            )
        })
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(tokens::SELECT_TEXT)
                .line_height(tokens::SELECT_LINE)
                .font_weight(appearance.weight)
                .text_color(appearance.text)
                .child(item.label.clone()),
        )
        .into_any_element()
}

fn render_section(label: SharedString, colors: &'static tokens::Colors) -> AnyElement {
    h_flex()
        .h(tokens::MENU_SECTION_HEIGHT)
        .px(tokens::MENU_ITEM_INSET)
        .pt(tokens::MENU_SECTION_TOP)
        .items_center()
        .text_size(tokens::TAG_TEXT)
        .line_height(tokens::MENU_SECTION_LINE)
        .font_weight(tokens::SELECT_WEIGHT)
        .text_color(rgb(colors.menu_section))
        .child(label)
        .into_any_element()
}

fn render_separator(colors: &'static tokens::Colors) -> AnyElement {
    div()
        .h(px(1.))
        .mx(tokens::MENU_SEPARATOR_X)
        .my(tokens::MENU_SEPARATOR_Y)
        .bg(rgba(colors.menu_separator))
        .into_any_element()
}
