// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Floating menu surface and option rows for [`super::SelectState`].

use gpui_kit::{
    accesskit::Toggled,
    base::TestSupportExt as _,
    component::select::{SelectDelegate, SelectItem},
    prelude::FluentBuilder,
};

use super::SelectState;
use crate::{
    ActiveTheme, AnyElement, App, Context, FontWeight, Hsla, Icon, IconName, IndexPath,
    InteractiveElement, IntoElement, Length, ListSizingBehavior, MouseButton, ParentElement, Role,
    ScrollableElement, Scrollbar, SharedString, Stateful, StatefulInteractiveElement, Styled,
    Window, div, h_flex, px, rems, rgb, rgba, tokens, uniform_list, v_flex,
};

impl<D> SelectState<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    pub(super) fn render_popup(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let colors = crate::Palette::current(cx).colors();
        let min_width = self.bounds.size.width.max(tokens::MENU_WIDTH);
        let sections = self.delegate.sections_count(cx);

        let mut surface = v_flex()
            .id("quiet-select-menu")
            .debug_selector(|| "quiet-select-menu".into())
            .test_support()
            .role(Role::Menu)
            .track_focus(&self.list_focus_handle)
            .occlude()
            .relative()
            .p(tokens::MENU_PADDING)
            .gap_0()
            .rounded(tokens::POPUP_RADIUS)
            .bg(rgb(colors.menu_bg))
            .shadow(colors.menu_elevation())
            .on_action(cx.listener(Self::on_select_up))
            .on_action(cx.listener(Self::on_select_down))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|state, _, window, cx| {
                state.clear_query_and_restore_cursor(window, cx);
                state.set_open(false, cx);
            }));

        surface = match self.presentation.menu_width {
            Length::Auto => surface.min_w(min_width).max_w(rems(31.25)),
            Length::Definite(width) => surface.w(width),
        };

        surface
            .when(self.searchable, |el| {
                el.child(crate::controls::menu_search_box(
                    "quiet-select-search",
                    &self.search_input,
                    cx,
                ))
            })
            .child(if sections <= 1 {
                self.render_flat_items(cx)
            } else {
                self.render_sectioned_items(sections, window, cx)
            })
            .into_any_element()
    }

    fn render_flat_items(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let count = self.delegate.items_count(0);
        if count == 0 {
            return render_empty_row(cx);
        }
        let list_scroll = self.list_scroll.clone();
        let list = uniform_list(
            "quiet-select-rows",
            count,
            cx.processor(move |state, range: std::ops::Range<usize>, window, cx| {
                range
                    .filter_map(|row| state.render_row(IndexPath::new(row), window, cx))
                    .collect()
            }),
        )
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .track_scroll(&self.list_scroll)
        .w_full()
        .h(tokens::MENU_ITEM_HEIGHT * count as f32)
        .max_h(self.presentation.menu_max_h);

        // Pin the rail to the list's own box; in flow it would paint past the menu.
        div()
            .relative()
            .w_full()
            .child(list)
            .child(
                div()
                    .debug_selector(|| "quiet-select-scrollbar".into())
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(Scrollbar::width())
                    .child(Scrollbar::vertical(&list_scroll).viewport_from_layout()),
            )
            .into_any_element()
    }

    fn render_sectioned_items(
        &self,
        sections: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let mut children = Vec::new();
        for section in 0..sections {
            self.push_section_items(section, &mut children, window, cx);
        }
        div()
            .relative()
            .w_full()
            .child(
                v_flex()
                    .id("quiet-select-sections")
                    .w_full()
                    .max_h(self.presentation.menu_max_h)
                    .overflow_y_scroll()
                    .track_scroll(&self.section_scroll)
                    .children(children),
            )
            .vertical_scrollbar(&self.section_scroll)
            .into_any_element()
    }

    fn push_section_items(
        &self,
        section: usize,
        children: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let colors = crate::Palette::current(cx).colors();
        if section > 0 {
            children.push(
                div()
                    .h(px(1.))
                    .mx(tokens::MENU_SEPARATOR_X)
                    .my(tokens::MENU_SEPARATOR_Y)
                    .bg(rgba(colors.menu_separator))
                    .into_any_element(),
            );
        }
        let row_iter = (0..self.delegate.items_count(section))
            .filter_map(|row| self.render_row(IndexPath::new(row).section(section), window, cx));
        children.extend(row_iter);
    }

    fn render_row(
        &self,
        ix: IndexPath,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let item = self.delegate.item(ix)?;
        let colors = crate::Palette::current(cx).colors();
        let disabled = !self.delegate.is_item_enabled(ix, item, cx);
        let checked = self
            .selection
            .as_ref()
            .is_some_and(|(_, current)| current.value() == item.value());
        let highlighted = self.highlighted.is_some_and(|cur| cur.eq_row(ix));
        let (bg, text_color, weight) = row_palette(checked, highlighted, disabled, colors, cx);

        let row = Self::wire_row_interactions(
            h_flex()
                .id(ix)
                .role(Role::MenuItem)
                .aria_label(item.title())
                .aria_selected(highlighted)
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
                .when_some(bg, |el, bg| el.bg(bg)),
            ix,
            disabled,
            cx,
        )
        .test_support();

        Some(
            row.child(row_text(item.render(window, cx), text_color, weight))
                .when(checked, |el| {
                    el.child(
                        Icon::new(IconName::Check)
                            .size(tokens::MENU_CHECK_SIZE)
                            .text_color(rgb(colors.menu_accent)),
                    )
                })
                .into_any_element(),
        )
    }

    fn handle_row_hover(&mut self, ix: IndexPath, hovered: bool, cx: &mut Context<'_, Self>) {
        if hovered && self.highlighted != Some(ix) {
            self.highlighted = Some(ix);
            cx.notify();
        }
    }
    fn wire_row_interactions(
        row: Stateful<crate::Div>,
        ix: IndexPath,
        disabled: bool,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<crate::Div> {
        if disabled {
            return row.cursor_default();
        }
        row.cursor_pointer()
            .on_hover(cx.listener(move |state, hovered, _, cx| {
                state.handle_row_hover(ix, *hovered, cx);
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |state, _, window, cx| {
                state.confirm_index(ix, window, cx);
            }))
    }
}

fn row_palette(
    checked: bool,
    highlighted: bool,
    disabled: bool,
    colors: &'static crate::palette_colors::Colors,
    cx: &App,
) -> (Option<Hsla>, Hsla, FontWeight) {
    if disabled {
        return (
            None,
            cx.theme().muted_foreground.opacity(0.55),
            tokens::INPUT_WEIGHT,
        );
    }
    if checked {
        return (
            Some(rgb(colors.menu_selected_bg).into()),
            rgb(colors.menu_accent).into(),
            FontWeight::BOLD,
        );
    }
    (
        highlighted.then(|| rgba(colors.menu_hover).into()),
        cx.theme().foreground,
        tokens::INPUT_WEIGHT,
    )
}

fn row_text(content: impl IntoElement, text_color: Hsla, weight: FontWeight) -> AnyElement {
    div()
        .min_w_0()
        .flex_1()
        .truncate()
        .text_size(tokens::SELECT_TEXT)
        .line_height(tokens::SELECT_LINE)
        .font_weight(weight)
        .text_color(text_color)
        .child(content)
        .into_any_element()
}

fn render_empty_row(cx: &App) -> AnyElement {
    h_flex()
        .h(tokens::MENU_ITEM_HEIGHT)
        .px(tokens::MENU_ITEM_INSET)
        .items_center()
        .justify_center()
        .text_size(tokens::SELECT_TEXT)
        .text_color(cx.theme().muted_foreground)
        .child(SharedString::from("—"))
        .into_any_element()
}
