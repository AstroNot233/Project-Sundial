// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Menu entry and item builders for [`super::QuietMenu`].

use std::rc::Rc;

use crate::{App, ElementId, Icon, SharedString, Window};

pub(super) type ClickHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// An item in a [`super::QuietMenu`].
pub struct QuietMenuItem {
    pub(super) id: Option<ElementId>,
    pub(super) label: SharedString,
    pub(super) subtitle: Option<SharedString>,
    pub(super) icon: Option<Icon>,
    pub(super) checked: Option<bool>,
    pub(super) danger: bool,
    pub(super) disabled: bool,
    pub(super) pinned: bool,
    pub(super) on_click: Option<ClickHandler>,
}

impl QuietMenuItem {
    /// Labeled interactive row for a Quiet menu.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            id: None,
            label: label.into(),
            subtitle: None,
            icon: None,
            checked: None,
            danger: false,
            disabled: false,
            pinned: false,
            on_click: None,
        }
    }

    /// Assigns an explicit element ID for testing or state correlation.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Secondary line below the title for rich picker rows (`48px` height).
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Keeps this item visible at the bottom of a searchable menu regardless of filter text.
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    /// Optional 16px leading icon beside the item label.
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Marks this item as a checkable option and sets its current checked state.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Styles this item with the destructive danger tint.
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    /// Disables pointer and keyboard interaction for this item.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Registers a click handler invoked after the menu dismisses.
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    pub(super) fn is_interactive(&self) -> bool {
        !self.disabled
    }

    pub(super) fn matches_query(&self, query: &str) -> bool {
        if self.pinned || query.is_empty() {
            return true;
        }
        let query = query.to_lowercase();
        self.label.to_lowercase().contains(&query)
            || self
                .subtitle
                .as_ref()
                .is_some_and(|subtitle| subtitle.to_lowercase().contains(&query))
    }
}

pub(super) enum MenuEntry {
    Section(SharedString),
    Separator,
    Item(Box<QuietMenuItem>),
}
