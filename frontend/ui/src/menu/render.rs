// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Rendering helpers for Quiet menu entries and states.

use gpui_kit::{
    accesskit::Toggled,
    base::{LogicalStyledExt, TestSupportExt},
    prelude::FluentBuilder,
};

use crate::{
    ActiveTheme, AnyElement, App, Context, ElementId, Entity, FontWeight, Hsla, Icon, IconName,
    Input, InputState, InteractiveElement, IntoElement, MouseButton, ParentElement, Role,
    SharedString, Sizable, StatefulInteractiveElement, Styled, div, h_flex, px, rgb, rgba, tokens,
    v_flex,
};

use super::{MenuEntry, QuietMenu, QuietMenuItem};

struct ItemAppearance {
    bg: Option<Hsla>,
    text: Hsla,
    icon: Hsla,
    weight: FontWeight,
}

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

pub(super) fn scroll_to_checked(
    entries: &[MenuEntry],
    scroll_handle: &crate::ScrollHandle,
    frames_left: &mut u8,
    cx: &mut Context<'_, QuietMenu>,
) {
    if *frames_left == 0 {
        return;
    }
    let checked_index = entries.iter().position(|entry| match entry {
        MenuEntry::Item(item) => item.checked == Some(true),
        _ => false,
    });
    let Some(index) = checked_index.filter(|index| *index > 0) else {
        *frames_left = 0;
        return;
    };
    if let (Some(first), Some(checked)) = (
        scroll_handle.bounds_for_item(0),
        scroll_handle.bounds_for_item(index),
    ) {
        *frames_left = 0;
        let mut offset = scroll_handle.offset();
        offset.y = first.top() - checked.top();
        scroll_handle.set_offset(offset);
        return;
    }
    *frames_left -= 1;
    cx.notify();
}

pub(super) fn visible_entry_indices(entries: &[MenuEntry], query: &str) -> Vec<usize> {
    let query = query.trim();
    let mut kept = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let include = match entry {
            MenuEntry::Section(_) | MenuEntry::Separator => true,
            MenuEntry::Item(item) => item.matches_query(query),
        };
        if include {
            kept.push(index);
        }
    }
    let mut visible = Vec::with_capacity(kept.len());
    for pos in 0..kept.len() {
        let index = kept[pos];
        let next = kept.get(pos + 1).map(|i| &entries[*i]);
        match &entries[index] {
            MenuEntry::Section(_) if !has_visible_item(entries, &kept[pos + 1..]) => {}
            MenuEntry::Separator
                if visible.is_empty()
                    || matches!(
                        visible.last().map(|i: &usize| &entries[*i]),
                        Some(MenuEntry::Separator)
                    )
                    || next.is_none() => {}
            _ => visible.push(index),
        }
    }
    visible
}

fn has_visible_item(entries: &[MenuEntry], rest: &[usize]) -> bool {
    for &index in rest {
        match &entries[index] {
            MenuEntry::Section(_) => return false,
            MenuEntry::Item(_) => return true,
            MenuEntry::Separator => {}
        }
    }
    false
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
    let rich = item.subtitle.is_some();
    let appearance = item_appearance(item, checked, highlighted, rich, colors, cx);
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
        .h(if rich {
            tokens::MENU_PICKER_ROW_HEIGHT
        } else {
            tokens::MENU_ITEM_HEIGHT
        })
        .ps(
            if rich {
                tokens::MENU_PICKER_ROW_START
            } else {
                tokens::MENU_ITEM_INSET
            },
            cx,
        )
        .pe(tokens::MENU_ITEM_INSET, cx)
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

    row.child(item_content(item, &appearance, colors))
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
    rich: bool,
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
            weight: if rich {
                FontWeight::EXTRA_BOLD
            } else {
                FontWeight::BOLD
            },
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
        weight: if rich {
            tokens::SELECT_WEIGHT
        } else {
            tokens::INPUT_WEIGHT
        },
    }
}

fn item_content(
    item: &QuietMenuItem,
    appearance: &ItemAppearance,
    colors: &'static tokens::Colors,
) -> AnyElement {
    let rich = item.subtitle.is_some();
    let label = div()
        .min_w_0()
        .truncate()
        .text_size(tokens::SELECT_TEXT)
        .line_height(tokens::SELECT_LINE)
        .font_weight(appearance.weight)
        .text_color(appearance.text)
        .child(item.label.clone());
    let text = match item.subtitle.as_ref() {
        Some(subtitle) => v_flex()
            .min_w_0()
            .gap(px(1.))
            .child(label)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(tokens::TAG_TEXT)
                    .line_height(tokens::MENU_PICKER_SUBTITLE_LINE)
                    .font_weight(tokens::INPUT_WEIGHT)
                    .text_color(rgb(colors.menu_section))
                    .child(subtitle.clone()),
            )
            .into_any_element(),
        None => label.into_any_element(),
    };
    h_flex()
        .min_w_0()
        .flex_1()
        .items_center()
        .gap(tokens::MENU_ITEM_INSET)
        .when_some(item.icon.clone(), |group, icon| {
            group.child(item_leading_icon(icon, rich, appearance.icon, colors))
        })
        .child(text)
        .into_any_element()
}

fn item_leading_icon(
    icon: Icon,
    rich: bool,
    color: Hsla,
    colors: &'static tokens::Colors,
) -> AnyElement {
    if !rich {
        return icon
            .size(tokens::MENU_ICON_SIZE)
            .text_color(color)
            .into_any_element();
    }
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(tokens::MENU_PICKER_ICON_WELL)
        .rounded(tokens::MENU_PICKER_ICON_RADIUS)
        .bg(rgb(colors.menu_picker_well))
        .shadow(colors.menu_picker_well_elevation())
        .child(icon.size(tokens::MENU_PICKER_ICON_SIZE).text_color(color))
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
