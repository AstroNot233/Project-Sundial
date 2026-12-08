// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Interactive filter popup view for [`super::QuietFilterMenu`].

use gpui_kit::{
    accesskit::Toggled,
    base::{TestSupportExt, actions::Cancel},
    prelude::FluentBuilder,
};

use crate::{
    ActiveTheme, Anchor, AnyElement, App, AppContext, Button, Context, Disableable, DismissEvent,
    ElementId, EventEmitter, FocusHandle, Focusable, FontWeight, Icon, IconName,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render, Role,
    StatefulInteractiveElement, Styled, Window, div, h_flex, primary_button, px, rgb, rgba,
    secondary_button, tokens, v_flex,
};

use super::{
    anchored::anchored_view_popup,
    filter::{QuietFilterItem, QuietFilterMenu},
};

const FOOTER_GAP: crate::Pixels = px(8.);

pub(super) struct QuietFilterView {
    focus_handle: FocusHandle,
    config: QuietFilterMenu,
    draft: Vec<bool>,
}

impl QuietFilterView {
    pub(super) fn new(config: QuietFilterMenu, cx: &mut App) -> Self {
        let draft = config.items.iter().map(|item| item.checked).collect();
        Self {
            focus_handle: cx.focus_handle(),
            config,
            draft,
        }
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        if let Some(value) = self.draft.get_mut(index) {
            *value = !*value;
            cx.notify();
        }
    }

    fn clear_all(&mut self, cx: &mut Context<'_, Self>) {
        self.draft.fill(false);
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<'_, Self>) {
        for (slot, item) in self.draft.iter_mut().zip(&self.config.items) {
            *slot = item.checked;
        }
        cx.notify();
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let handler = self.config.on_apply.clone();
        let selection = self.draft.clone();
        cx.emit(DismissEvent);
        if let Some(handler) = handler {
            handler(&selection, window, cx);
        }
    }
}

impl EventEmitter<DismissEvent> for QuietFilterView {}

impl Focusable for QuietFilterView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for QuietFilterView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let colors = crate::Palette::current(cx).colors();
        let selected_count = self.draft.iter().filter(|checked| **checked).count();
        v_flex()
            .id("quiet-filter-menu")
            .test_support()
            .role(Role::Dialog)
            .track_focus(&self.focus_handle)
            .occlude()
            .w(tokens::MENU_FILTER_WIDTH)
            .p(tokens::MENU_PADDING)
            .rounded(tokens::POPUP_RADIUS)
            .bg(rgb(colors.menu_bg))
            .shadow(colors.menu_elevation())
            .on_action(cx.listener(|_, _: &Cancel, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }))
            .child(render_header(&self.config, colors, cx))
            .children(
                self.config.items.iter().enumerate().map(|(index, item)| {
                    render_filter_row(index, item, self.draft[index], colors, cx)
                }),
            )
            .child(
                div()
                    .h(px(1.))
                    .mx(tokens::MENU_SEPARATOR_X)
                    .my(tokens::MENU_SEPARATOR_Y)
                    .bg(rgba(colors.menu_separator)),
            )
            .child(render_footer(&self.config, selected_count, cx))
    }
}

fn render_header(
    config: &QuietFilterMenu,
    colors: &'static crate::palette_colors::Colors,
    cx: &mut Context<'_, QuietFilterView>,
) -> AnyElement {
    h_flex()
        .h(tokens::MENU_ITEM_HEIGHT)
        .px(tokens::MENU_ITEM_INSET)
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(tokens::SELECT_TEXT)
                .line_height(tokens::SELECT_LINE)
                .font_weight(tokens::ACTION_WEIGHT)
                .text_color(cx.theme().foreground)
                .child(config.title.clone()),
        )
        .child(
            div()
                .id("quiet-filter-clear")
                .test_support()
                .cursor_pointer()
                .text_size(tokens::MENU_FILTER_ACTION_TEXT)
                .line_height(tokens::MENU_SECTION_LINE)
                .font_weight(tokens::SELECT_WEIGHT)
                .text_color(rgb(colors.menu_accent))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|view, _, _, cx| view.clear_all(cx)))
                .child(config.clear_label.clone()),
        )
        .into_any_element()
}

fn render_filter_checkbox(
    checked: bool,
    colors: &'static crate::palette_colors::Colors,
) -> AnyElement {
    h_flex()
        .size(tokens::MENU_CHECKBOX_SIZE)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(tokens::CHECKBOX_RADIUS)
        .when(checked, |box_el| {
            box_el.bg(rgb(colors.menu_accent)).child(
                Icon::new(IconName::Check)
                    .size(tokens::MENU_CHECKBOX_TICK)
                    .text_color(rgb(colors.menu_checkbox_tick)),
            )
        })
        .when(!checked, |box_el| {
            box_el
                .bg(rgb(colors.menu_search_bg))
                .shadow(colors.menu_recessed_elevation())
        })
        .into_any_element()
}

fn render_filter_row(
    index: usize,
    item: &QuietFilterItem,
    checked: bool,
    colors: &'static crate::palette_colors::Colors,
    cx: &mut Context<'_, QuietFilterView>,
) -> AnyElement {
    let foreground = cx.theme().foreground;
    let row_id = item.id.clone().unwrap_or(ElementId::Integer(index as u64));
    h_flex()
        .id(row_id)
        .test_support()
        .role(Role::CheckBox)
        .aria_label(item.label.clone())
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        })
        .w_full()
        .h(tokens::MENU_ITEM_HEIGHT)
        .px(tokens::MENU_ITEM_INSET)
        .rounded(tokens::MENU_ITEM_RADIUS)
        .items_center()
        .justify_between()
        .gap(tokens::MENU_ITEM_INSET)
        .cursor_pointer()
        .hover(|row| row.bg(rgba(colors.menu_hover)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |view, _, _, cx| view.toggle(index, cx)))
        .child(
            h_flex()
                .min_w_0()
                .flex_1()
                .items_center()
                .gap(tokens::MENU_ITEM_INSET)
                .child(render_filter_checkbox(checked, colors))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(tokens::SELECT_TEXT)
                        .line_height(tokens::SELECT_LINE)
                        .font_weight(if checked {
                            FontWeight::BOLD
                        } else {
                            tokens::INPUT_WEIGHT
                        })
                        .text_color(foreground)
                        .child(item.label.clone()),
                ),
        )
        .when_some(item.count.clone(), |row, count| {
            row.child(
                div()
                    .flex_shrink_0()
                    .text_size(tokens::TAG_TEXT)
                    .line_height(tokens::MENU_SECTION_LINE)
                    .font_weight(tokens::SELECT_WEIGHT)
                    .text_color(rgb(colors.menu_section))
                    .child(count),
            )
        })
        .into_any_element()
}

fn render_footer(
    config: &QuietFilterMenu,
    selected_count: usize,
    cx: &mut Context<'_, QuietFilterView>,
) -> AnyElement {
    let apply_text = (config.apply_label)(selected_count);
    let reset = secondary_button("quiet-filter-reset", false, cx)
        .flex_1()
        .h_full()
        .rounded(tokens::SMALL_BUTTON_RADIUS)
        .text_size(tokens::SELECT_TEXT)
        .font_weight(FontWeight::BOLD)
        .label(config.reset_label.clone())
        .on_click(cx.listener(|view, _, _, cx| view.reset(cx)));
    let apply = primary_button("quiet-filter-apply", false, cx)
        .flex_1()
        .h_full()
        .rounded(tokens::SMALL_BUTTON_RADIUS)
        .text_size(tokens::SELECT_TEXT)
        .label(apply_text)
        .on_click(cx.listener(|view, _, window, cx| view.apply(window, cx)));

    h_flex()
        .w_full()
        .h(tokens::MENU_FILTER_FOOTER_HEIGHT)
        .px(tokens::MENU_FILTER_FOOTER_X)
        .py(tokens::MENU_FILTER_FOOTER_Y)
        .gap(FOOTER_GAP)
        .items_center()
        .child(reset)
        .child(apply)
        .into_any_element()
}

/// Attaches an Ardot `Menu/Filter` dropdown to a button trigger.
pub fn quiet_filter_dropdown(
    mut trigger: Button,
    anchor: Anchor,
    disabled: bool,
    build: impl Fn(&mut Window, &App) -> QuietFilterMenu + 'static,
) -> AnyElement {
    if disabled {
        return trigger.disabled(true).into_any_element();
    }
    let id = trigger
        .interactivity()
        .element_id
        .clone()
        .unwrap_or_else(|| ElementId::Name("quiet-filter-dropdown".into()));
    anchored_view_popup(id, trigger, anchor, true, move |window, cx| {
        let config = build(window, cx);
        cx.new(|cx| QuietFilterView::new(config, cx))
    })
}
