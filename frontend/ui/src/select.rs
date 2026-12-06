// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Single-choice select control with Ardot's Quiet dropdown popup.

mod popup;
mod render;
mod state;

use std::marker::PhantomData;

use gpui_kit::{
    base::Select as BaseSelect,
    component::select::{SelectDelegate, SelectItem},
    prelude::FluentBuilder,
};

use crate::{
    App, DismissEvent, ElementId, Entity, EventEmitter, FocusHandle, Focusable, Icon, IndexPath,
    IntoElement, Length, ParentElement, RenderOnce, SharedString, Sizable, Size, StyleRefinement,
    Styled, Window, rems, tokens,
};

pub use state::SelectState;

/// Confirmation event emitted by [`SelectState`] when an item is chosen.
pub enum SelectEvent<D: SelectDelegate + 'static>
where
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    Confirm(Option<<D::Item as SelectItem>::Value>),
}

/// Anchored single-choice dropdown presenting Quiet's 12px borderless menu.
#[derive(gpui_kit::IntoElement)]
pub struct Select<D: SelectDelegate + 'static>
where
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    id: ElementId,
    state: Entity<SelectState<D>>,
    disabled: bool,
    active: bool,
    accessibility_label: Option<SharedString>,
    placeholder: Option<SharedString>,
    search_placeholder: Option<SharedString>,
    title_prefix: Option<SharedString>,
    menu_width: Length,
    menu_max_h: Length,
    icon: Option<Icon>,
    style: StyleRefinement,
    _marker: PhantomData<D>,
}

impl<D> Select<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    /// Element bound to an existing [`SelectState`].
    pub fn new(state: &Entity<SelectState<D>>) -> Self {
        Self {
            id: ("select", state.entity_id()).into(),
            state: state.clone(),
            disabled: false,
            active: false,
            accessibility_label: None,
            placeholder: None,
            search_placeholder: None,
            title_prefix: None,
            menu_width: Length::Auto,
            menu_max_h: rems(20.).into(),
            icon: None,
            style: StyleRefinement::default(),
            _marker: PhantomData,
        }
    }

    /// Assigns an explicit element ID for the select root.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// Screen-reader name describing the select's purpose.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    /// Placeholder text rendered when no item is selected.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Placeholder text inside the menu's search field when searchable.
    pub fn search_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.search_placeholder = Some(placeholder.into());
        self
    }

    /// Prefix prepended before the active selection title in the trigger.
    pub fn title_prefix(mut self, prefix: impl Into<SharedString>) -> Self {
        self.title_prefix = Some(prefix.into());
        self
    }

    /// Minimum or fixed width of the floating dropdown surface.
    pub fn menu_width(mut self, width: impl Into<Length>) -> Self {
        self.menu_width = width.into();
        self
    }

    /// Maximum height of the scrollable option list.
    pub fn menu_max_h(mut self, max_h: impl Into<Length>) -> Self {
        self.menu_max_h = max_h.into();
        self
    }

    /// Disables trigger interaction and menu opening.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Custom trailing icon replacing the default chevron.
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub(crate) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
}

impl<D> Sizable for Select<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    fn with_size(self, _: impl Into<Size>) -> Self {
        self
    }
}

impl<D> Styled for Select<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl<D> RenderOnce for Select<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.state.update(cx, |state, cx| {
            state.disabled = self.disabled;
            state.active = self.active;
            state.placeholder = self.placeholder;
            state.search_placeholder = self.search_placeholder;
            state.title_prefix = self.title_prefix;
            state.menu_width = self.menu_width;
            state.menu_max_h = self.menu_max_h;
            state.icon = self.icon;
            state.trigger_style = self.style;
            state.update_search_placeholder(window, cx);
        });

        let read = self.state.read(cx);
        let is_open = read.open;
        let focus_handle = read.focus_handle.clone();
        let content_focus_handle = read.content_focus_handle(cx);
        let value = read.accessibility_value();
        let open_state = self.state.clone();
        let dismiss_state = self.state.clone();
        let confirm_state = self.state.clone();

        BaseSelect::new(self.id)
            .open(is_open)
            .disabled(self.disabled)
            .when_some(self.accessibility_label, |el, label| {
                el.accessibility_label(label)
            })
            .focus_handle(&focus_handle)
            .content_focus_handle(&content_focus_handle)
            .accessibility_value(value)
            .on_open_change(move |open, window, cx| on_open_change(&open_state, open, window, cx))
            .on_dismiss(move |window, cx| on_dismiss(&dismiss_state, window, cx))
            .on_confirm(move |window, cx| on_confirm(&confirm_state, window, cx))
            .h(tokens::SELECT_HEIGHT)
            .child(self.state)
    }
}

fn on_open_change<D>(state: &Entity<SelectState<D>>, open: bool, window: &mut Window, cx: &mut App)
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    state.update(cx, |state, cx| state.handle_open_change(open, window, cx));
}

fn on_dismiss<D>(state: &Entity<SelectState<D>>, window: &mut Window, cx: &mut App)
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    state.update(cx, |state, cx| {
        state.clear_query_and_restore_cursor(window, cx)
    });
}

fn on_confirm<D>(state: &Entity<SelectState<D>>, window: &mut Window, cx: &mut App)
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    state.update(cx, |state, cx| state.confirm_highlighted(window, cx));
}

pub(super) fn collect_section_paths<D>(
    delegate: &D,
    section: usize,
    paths: &mut Vec<IndexPath>,
    cx: &App,
) where
    D: SelectDelegate,
{
    for row in 0..delegate.items_count(section) {
        let ix = IndexPath::new(row).section(section);
        if let Some(item) = delegate.item(ix)
            && delegate.is_item_enabled(ix, item, cx)
        {
            paths.push(ix);
        }
    }
}

impl<D> EventEmitter<SelectEvent<D>> for SelectState<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
}

impl<D> EventEmitter<DismissEvent> for SelectState<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
}

impl<D> Focusable for SelectState<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.open {
            self.content_focus_handle(cx)
        } else {
            self.focus_handle.clone()
        }
    }
}
