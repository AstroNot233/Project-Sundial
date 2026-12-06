// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! State lifecycle and keyboard navigation for [`super::Select`].

use gpui_kit::{
    UniformListScrollHandle,
    base::{
        DeferredPopover, GlobalState,
        actions::{SelectDown, SelectUp},
    },
    component::select::{SelectDelegate, SelectItem},
};

use crate::{
    App, AppContext, Bounds, Context, DismissEvent, Entity, FocusHandle, Focusable, Icon,
    IndexPath, InputEvent, InputState, Length, Pixels, ScrollHandle, ScrollStrategy, SharedString,
    StyleRefinement, Subscription, Task, Window, rems,
};

use super::SelectEvent;

/// Persistent state and open lifecycle for [`super::Select`].
pub struct SelectState<D: SelectDelegate + 'static>
where
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    pub(super) focus_handle: FocusHandle,
    pub(super) list_focus_handle: FocusHandle,
    pub(super) search_input: Entity<InputState>,
    pub(super) delegate: D,
    pub(super) selection: Option<(IndexPath, D::Item)>,
    pub(super) highlighted: Option<IndexPath>,
    pub(super) open: bool,
    pub(super) searchable: bool,
    pub(super) disabled: bool,
    pub(super) active: bool,
    pub(super) bounds: Bounds<Pixels>,
    pub(super) list_scroll: UniformListScrollHandle,
    pub(super) section_scroll: ScrollHandle,
    pub(super) scroll_to_checked_frames: u8,
    pub(super) deferred_context: Option<DeferredPopover>,
    pub(super) placeholder: Option<SharedString>,
    pub(super) search_placeholder: Option<SharedString>,
    pub(super) applied_search_placeholder: SharedString,
    pub(super) title_prefix: Option<SharedString>,
    pub(super) menu_width: Length,
    pub(super) menu_max_h: Length,
    pub(super) icon: Option<Icon>,
    pub(super) trigger_style: StyleRefinement,
    search_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl<D> SelectState<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    /// State initialized with a delegate and optional preselected index.
    pub fn new(
        delegate: D,
        selected_index: Option<IndexPath>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let list_focus_handle = cx.focus_handle();
        let search_input = cx.new(|cx| InputState::new(window, cx));
        let search_focus_handle = search_input.focus_handle(cx);
        let selection = selected_index.and_then(|ix| delegate.item(ix).cloned().map(|it| (ix, it)));
        let highlighted = selection.as_ref().map(|(ix, _)| *ix);

        let subscriptions = vec![
            cx.on_blur(&focus_handle, window, Self::on_blur),
            cx.on_blur(&list_focus_handle, window, Self::on_blur),
            cx.on_blur(&search_focus_handle, window, Self::on_blur),
            cx.subscribe_in(&search_input, window, Self::on_search_change),
        ];

        Self {
            focus_handle,
            list_focus_handle,
            search_input,
            delegate,
            selection,
            highlighted,
            open: false,
            searchable: false,
            disabled: false,
            active: false,
            bounds: Bounds::default(),
            list_scroll: UniformListScrollHandle::default(),
            section_scroll: ScrollHandle::default(),
            scroll_to_checked_frames: 0,
            deferred_context: None,
            placeholder: None,
            search_placeholder: None,
            applied_search_placeholder: SharedString::default(),
            title_prefix: None,
            menu_width: Length::Auto,
            menu_max_h: rems(20.).into(),
            icon: None,
            trigger_style: StyleRefinement::default(),
            search_task: None,
            _subscriptions: subscriptions,
        }
    }

    /// Shows a recessed search box at the top of the menu when open.
    pub fn searchable(mut self, searchable: bool) -> Self {
        self.searchable = searchable;
        self
    }

    /// Direct selection change targeting an index path without emitting a confirm event.
    pub fn set_selected_index(
        &mut self,
        selected_index: Option<IndexPath>,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.selection =
            selected_index.and_then(|ix| self.delegate.item(ix).cloned().map(|item| (ix, item)));
        self.highlighted = self.selection.as_ref().map(|(ix, _)| *ix);
        cx.notify();
    }

    /// Clears any search filter and selects the item matching `selected_value`.
    pub fn set_selected_value(
        &mut self,
        selected_value: &<D::Item as SelectItem>::Value,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.clear_query(window, cx);
        let ix = self.delegate.position(selected_value);
        self.set_selected_index(ix, window, cx);
    }

    /// Replaces the item delegate while preserving any matching selection value.
    pub fn set_items(&mut self, items: D, _: &mut Window, cx: &mut Context<'_, Self>) {
        let selection = self.selection.take().and_then(|(_, item)| {
            let ix = items.position(item.value())?;
            let replacement = items.item(ix)?.clone();
            Some((ix, replacement))
        });
        let cursor = self
            .highlighted
            .and_then(|ix| self.delegate.item(ix))
            .and_then(|item| items.position(item.value()));
        self.delegate = items;
        self.selection = selection;
        self.highlighted = cursor.or_else(|| self.selection.as_ref().map(|(ix, _)| *ix));
        cx.notify();
    }

    /// Currently committed selection index, if any.
    pub fn selected_index(&self, _: &App) -> Option<IndexPath> {
        self.selection.as_ref().map(|(ix, _)| *ix)
    }

    /// Currently committed value, if any.
    pub fn selected_value(&self) -> Option<&<D::Item as SelectItem>::Value> {
        self.selection.as_ref().map(|(_, item)| item.value())
    }

    /// Moves keyboard focus to the select trigger.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus_handle.focus(window, cx);
    }

    pub(super) fn content_focus_handle(&self, cx: &App) -> FocusHandle {
        if self.searchable {
            self.search_input.focus_handle(cx)
        } else {
            self.list_focus_handle.clone()
        }
    }

    fn on_blur(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.list_focus_handle.is_focused(window)
            || self
                .search_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            || self.focus_handle.is_focused(window)
        {
            return;
        }
        if self.open {
            self.clear_query_and_restore_cursor(window, cx);
            self.set_open(false, cx);
        }
    }

    fn on_search_change(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !matches!(event, InputEvent::Change) {
            return;
        }
        let query = input.read(cx).value();
        self.search_task = Some(self.delegate.perform_search(&query, window, cx));
        self.highlighted = self.first_enabled_index(cx);
        cx.notify();
    }

    fn clear_query(&mut self, window: &mut Window, cx: &mut App) {
        if self.search_input.read(cx).value().is_empty() {
            return;
        }
        self.search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.search_task = Some(self.delegate.perform_search("", window, cx));
    }

    pub(super) fn clear_query_and_restore_cursor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.clear_query(window, cx);
        self.highlighted = self.selection.as_ref().map(|(ix, _)| *ix);
        cx.notify();
    }

    pub(super) fn set_open(&mut self, open: bool, cx: &mut Context<'_, Self>) {
        let dismissed = self.open && !open;
        if !self.open && open {
            self.highlighted = self.selection.as_ref().map(|(ix, _)| *ix);
            self.scroll_to_checked_frames = 2;
        }
        self.open = open;
        self.deferred_context = open.then(|| GlobalState::register_deferred_popover(cx));
        if dismissed {
            cx.emit(DismissEvent);
        }
        cx.notify();
    }

    pub(super) fn open_from_trigger(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.disabled || self.open {
            return;
        }
        cx.stop_propagation();
        self.set_open(true, cx);
        self.content_focus_handle(cx).focus(window, cx);
    }

    pub(super) fn confirm_index(
        &mut self,
        ix: IndexPath,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(item) = self.delegate.item(ix).cloned() else {
            return;
        };
        if !self.delegate.is_item_enabled(ix, &item, cx) {
            return;
        }
        let value = item.value().clone();
        self.selection = Some((ix, item));
        self.clear_query(window, cx);
        if let Some(full_ix) = self.delegate.position(&value)
            && let Some((slot, _)) = self.selection.as_mut()
        {
            *slot = full_ix;
            self.highlighted = Some(full_ix);
        }
        self.set_open(false, cx);
        cx.defer_in(window, Self::focus_trigger_if_closed);
        cx.emit(SelectEvent::Confirm(Some(value)));
        cx.notify();
    }

    pub(super) fn confirm_highlighted(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let target = self
            .highlighted
            .or_else(|| self.selection.as_ref().map(|(ix, _)| *ix))
            .or_else(|| self.first_enabled_index(cx));
        match target {
            Some(ix) => self.confirm_index(ix, window, cx),
            None => {
                self.clear_query_and_restore_cursor(window, cx);
                self.set_open(false, cx);
                cx.defer_in(window, Self::focus_trigger_if_closed);
            }
        }
    }

    fn focus_trigger_if_closed(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.open {
            self.focus_handle.focus(window, cx);
        }
    }

    pub(super) fn enabled_paths(&self, cx: &App) -> Vec<IndexPath> {
        let mut paths = Vec::new();
        for section in 0..self.delegate.sections_count(cx) {
            super::collect_section_paths(&self.delegate, section, &mut paths, cx);
        }
        paths
    }

    fn first_enabled_index(&self, cx: &App) -> Option<IndexPath> {
        self.enabled_paths(cx).into_iter().next()
    }

    fn move_highlight(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let paths = self.enabled_paths(cx);
        if paths.is_empty() {
            return;
        }
        let current = self
            .highlighted
            .and_then(|cur| paths.iter().position(|p| p.eq_row(cur)));
        let next_pos = match (current, forward) {
            (Some(pos), true) => (pos + 1) % paths.len(),
            (Some(0), false) => paths.len() - 1,
            (Some(pos), false) => pos - 1,
            (None, true) => 0,
            (None, false) => paths.len() - 1,
        };
        let next = paths[next_pos];
        self.highlighted = Some(next);
        if self.delegate.sections_count(cx) <= 1 {
            self.list_scroll
                .scroll_to_item(next.row, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    pub(super) fn on_select_up(
        &mut self,
        _: &SelectUp,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        self.move_highlight(false, cx);
    }

    pub(super) fn on_select_down(
        &mut self,
        _: &SelectDown,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        self.move_highlight(true, cx);
    }

    pub(super) fn accessibility_value(&self) -> SharedString {
        if let Some((_, item)) = self.selection.as_ref() {
            return match self.title_prefix.as_ref() {
                Some(prefix) => format!("{prefix}{}", item.title()).into(),
                None => item.title(),
            };
        }
        self.placeholder.clone().unwrap_or_else(|| "Select".into())
    }

    pub(super) fn update_search_placeholder(&mut self, window: &mut Window, cx: &mut App) {
        let placeholder = self.search_placeholder.clone().unwrap_or_default();
        if self.applied_search_placeholder == placeholder {
            return;
        }
        self.applied_search_placeholder = placeholder.clone();
        self.search_input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx)
        });
    }

    pub(super) fn handle_open_change(
        &mut self,
        open: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !open {
            self.clear_query_and_restore_cursor(window, cx);
        }
        self.set_open(open, cx);
    }
}
