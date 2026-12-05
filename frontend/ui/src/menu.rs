// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Quiet dropdown menus implementing Ardot's dark and light menu specifications.

mod dropdown;
mod item;
mod render;

use gpui_kit::{
    base::{
        TestSupportExt,
        actions::{Cancel, Confirm, SelectDown, SelectUp},
    },
    prelude::FluentBuilder,
};

use crate::{
    App, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, KeyDownEvent, Modifiers, Palette, ParentElement, Pixels, Render, Role,
    ScrollHandle, ScrollableElement, SharedString, StatefulInteractiveElement, Styled, Window,
    rems, rgb, tokens, v_flex,
};

pub use dropdown::quiet_dropdown;
use item::MenuEntry;
pub use item::QuietMenuItem;

const SCROLL_TO_CHECKED_FRAMES: u8 = 4;

/// Quiet dropdown menu surface matching Ardot's Menu specification.
pub struct QuietMenu {
    focus_handle: FocusHandle,
    entries: Vec<MenuEntry>,
    highlighted_index: Option<usize>,
    min_width: Option<Pixels>,
    max_width: Option<Pixels>,
    max_height: Option<Pixels>,
    scrollable: bool,
    scroll_handle: ScrollHandle,
    scroll_to_checked_frames: u8,
}

impl QuietMenu {
    fn new(cx: &mut App) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            entries: Vec::new(),
            highlighted_index: None,
            min_width: None,
            max_width: None,
            max_height: None,
            scrollable: false,
            scroll_handle: ScrollHandle::default(),
            scroll_to_checked_frames: SCROLL_TO_CHECKED_FRAMES,
        }
    }

    /// Appends a non-interactive section heading.
    pub fn section(mut self, label: impl Into<SharedString>) -> Self {
        self.entries.push(MenuEntry::Section(label.into()));
        self
    }

    /// Appends a 1px horizontal divider, ignoring leading or duplicate dividers.
    pub fn separator(mut self) -> Self {
        if self.entries.is_empty() || matches!(self.entries.last(), Some(MenuEntry::Separator)) {
            return self;
        }
        self.entries.push(MenuEntry::Separator);
        self
    }

    /// Appends a menu item.
    pub fn item(mut self, item: QuietMenuItem) -> Self {
        self.entries.push(MenuEntry::Item(Box::new(item)));
        self
    }

    /// Overrides the default 224px minimum menu width.
    pub fn min_w(mut self, width: Pixels) -> Self {
        self.min_width = Some(width);
        self
    }

    /// Overrides the default maximum menu width.
    pub fn max_w(mut self, width: Pixels) -> Self {
        self.max_width = Some(width);
        self
    }

    /// Overrides the default maximum height when scrollable.
    pub fn max_h(mut self, height: Pixels) -> Self {
        self.max_height = Some(height);
        self
    }

    /// Enables vertical scrolling and a scrollbar for long option lists.
    pub fn scrollable(mut self, scrollable: bool) -> Self {
        self.scrollable = scrollable;
        self
    }

    fn interactive_indices(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| match entry {
                MenuEntry::Item(item) if item.is_interactive() => Some(index),
                _ => None,
            })
    }

    fn highlight(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        if self.highlighted_index == Some(index) {
            return;
        }
        self.highlighted_index = Some(index);
        if self.scrollable {
            self.scroll_handle.scroll_to_item(index);
        }
        cx.notify();
    }

    fn move_highlight(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let next = if forward {
            match self.highlighted_index {
                Some(current) => self
                    .interactive_indices()
                    .find(|index| *index > current)
                    .or_else(|| self.interactive_indices().next()),
                None => self.interactive_indices().next(),
            }
        } else {
            let current = self.highlighted_index.unwrap_or(0);
            self.interactive_indices()
                .rfind(|index| *index < current)
                .or_else(|| self.interactive_indices().next_back())
        };
        if let Some(index) = next {
            self.highlight(index, cx);
        }
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(MenuEntry::Item(item)) = self.entries.get(index) else {
            return;
        };
        if !item.is_interactive() {
            return;
        }
        let handler = item.on_click.clone();
        self.dismiss_menu(cx);
        if let Some(handler) = handler {
            handler(window, cx);
        }
    }

    fn dismiss_menu(&mut self, cx: &mut Context<'_, Self>) {
        self.highlighted_index = None;
        cx.emit(DismissEvent);
    }

    fn handle_item_hover(
        &mut self,
        index: usize,
        hovered: bool,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        if hovered {
            self.highlight(index, cx);
        } else if self.highlighted_index == Some(index) && !window.last_input_was_keyboard() {
            self.highlighted_index = None;
            cx.notify();
        }
    }

    fn on_select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<'_, Self>) {
        cx.stop_propagation();
        self.move_highlight(false, cx);
    }

    fn on_select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<'_, Self>) {
        cx.stop_propagation();
        self.move_highlight(true, cx);
    }

    fn on_confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<'_, Self>) {
        cx.stop_propagation();
        let Some(index) = self.highlighted_index else {
            self.dismiss_menu(cx);
            return;
        };
        self.activate(index, window, cx);
    }

    fn on_cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<'_, Self>) {
        cx.stop_propagation();
        self.dismiss_menu(cx);
    }

    fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if event.keystroke.modifiers != Modifiers::none() {
            return;
        }
        match event.keystroke.key.as_str() {
            "space" => {
                cx.stop_propagation();
                self.activate_highlighted(window, cx);
            }
            "home" => {
                cx.stop_propagation();
                self.highlight_edge(true, cx);
            }
            "end" => {
                cx.stop_propagation();
                self.highlight_edge(false, cx);
            }
            _ => {}
        }
    }

    fn activate_highlighted(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(index) = self.highlighted_index {
            self.activate(index, window, cx);
        }
    }

    fn highlight_edge(&mut self, first: bool, cx: &mut Context<'_, Self>) {
        let target = if first {
            self.interactive_indices().next()
        } else {
            self.interactive_indices().next_back()
        };
        if let Some(index) = target {
            self.highlight(index, cx);
        }
    }

    fn on_mouse_down_out(
        &mut self,
        _: &gpui_kit::MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.dismiss_menu(cx);
    }

    fn scroll_to_checked_item(&mut self, cx: &mut Context<'_, Self>) {
        if !self.scrollable || self.scroll_to_checked_frames == 0 {
            return;
        }
        let checked_index = self.entries.iter().position(|entry| match entry {
            MenuEntry::Item(item) => item.checked == Some(true),
            _ => false,
        });
        let Some(index) = checked_index.filter(|index| *index > 0) else {
            self.scroll_to_checked_frames = 0;
            return;
        };
        let first = self.scroll_handle.bounds_for_item(0);
        let checked = self.scroll_handle.bounds_for_item(index);
        if let (Some(first), Some(checked)) = (first, checked) {
            self.scroll_to_checked_frames = 0;
            let mut offset = self.scroll_handle.offset();
            offset.y = first.top() - checked.top();
            self.scroll_handle.set_offset(offset);
            return;
        }
        self.scroll_to_checked_frames -= 1;
        cx.notify();
    }
}

impl FluentBuilder for QuietMenu {}
impl EventEmitter<DismissEvent> for QuietMenu {}

impl Focusable for QuietMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for QuietMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.scroll_to_checked_item(cx);
        let colors = Palette::current(cx).colors();
        let entry_count = self.entries.len();
        let max_height = self.max_height.unwrap_or_else(|| {
            let half = window.window_bounds().get_bounds().size.height * 0.5;
            half.min(rems(28.125).to_pixels(window.rem_size()))
        });
        let min_width = self.min_width.unwrap_or(tokens::MENU_WIDTH);
        let max_width = self
            .max_width
            .unwrap_or_else(|| rems(31.25).to_pixels(window.rem_size()));

        v_flex()
            .id("quiet-menu")
            .test_support()
            .role(Role::Menu)
            .key_context("PopupMenu")
            .track_focus(&self.focus_handle)
            .occlude()
            .relative()
            .rounded(tokens::POPUP_RADIUS)
            .bg(rgb(colors.menu_bg))
            .shadow(colors.menu_elevation())
            .on_action(cx.listener(Self::on_select_up))
            .on_action(cx.listener(Self::on_select_down))
            .on_action(cx.listener(Self::on_confirm))
            .on_action(cx.listener(Self::on_cancel))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down_out(cx.listener(Self::on_mouse_down_out))
            .child(
                v_flex()
                    .id("items")
                    .p(tokens::MENU_PADDING)
                    .gap_0()
                    .min_w(min_width)
                    .max_w(max_width)
                    .when(self.scrollable, |list| {
                        list.max_h(max_height)
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                    })
                    .children(
                        self.entries
                            .iter()
                            .enumerate()
                            .filter(|(index, entry)| {
                                !(*index + 1 == entry_count
                                    && matches!(entry, MenuEntry::Separator))
                            })
                            .map(|(index, entry)| render::render_entry(self, index, entry, cx)),
                    ),
            )
            .when(self.scrollable, |menu| {
                menu.vertical_scrollbar(&self.scroll_handle)
            })
    }
}

#[cfg(test)]
#[path = "../../../tests/frontend/ui/src/menu.rs"]
mod tests;
