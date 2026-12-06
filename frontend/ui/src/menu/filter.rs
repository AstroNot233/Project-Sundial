// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Multi-select filter dropdown matching Ardot's `Menu/Filter` specification.

use std::rc::Rc;

use crate::{
    Anchor, AnyElement, App, AppContext, Button, Disableable, ElementId, InteractiveElement,
    IntoElement, SharedString, Window,
};

use super::{anchored::anchored_view_popup, filter_view::QuietFilterView};

pub(super) type ApplyHandler = Rc<dyn Fn(&[bool], &mut Window, &mut App)>;
pub(super) type CountLabel = Rc<dyn Fn(usize) -> SharedString>;

/// Option row in a [`QuietFilterMenu`].
pub struct QuietFilterItem {
    pub(super) id: Option<ElementId>,
    pub(super) label: SharedString,
    pub(super) count: Option<SharedString>,
    pub(super) checked: bool,
}

impl QuietFilterItem {
    /// Filterable choice rendered with a 16px checkbox and label.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            id: None,
            label: label.into(),
            count: None,
            checked: false,
        }
    }

    /// Assigns an explicit element ID for testing or automation.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Optional right-aligned result count rendered in muted 11px text.
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }

    /// Initial checked state when the filter menu opens.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

/// Configuration for Ardot's 248px multi-select `Menu/Filter` popup.
pub struct QuietFilterMenu {
    pub(super) title: SharedString,
    pub(super) clear_label: SharedString,
    pub(super) reset_label: SharedString,
    pub(super) apply_label: CountLabel,
    pub(super) items: Vec<QuietFilterItem>,
    pub(super) on_apply: Option<ApplyHandler>,
}

impl QuietFilterMenu {
    /// Filter menu with header title and localized clear/reset/apply labels.
    pub fn new(
        title: impl Into<SharedString>,
        clear_label: impl Into<SharedString>,
        reset_label: impl Into<SharedString>,
        apply_label: impl Fn(usize) -> SharedString + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            clear_label: clear_label.into(),
            reset_label: reset_label.into(),
            apply_label: Rc::new(apply_label),
            items: Vec::new(),
            on_apply: None,
        }
    }

    /// Appends a checkbox filter row.
    pub fn item(mut self, item: QuietFilterItem) -> Self {
        self.items.push(item);
        self
    }

    /// Registers a callback invoked with each item's checked flag on Apply.
    pub fn on_apply(mut self, handler: impl Fn(&[bool], &mut Window, &mut App) + 'static) -> Self {
        self.on_apply = Some(Rc::new(handler));
        self
    }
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
