// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Axolotl button wrapper with centered hover tooltip presentation and toggle control.

use std::time::Duration;

use gpui_kit::component::{
    Disableable, FocusableExt, Icon, Placement, RoleOverride, Selectable, Sizable, Size,
    button::{Button as KitButton, ButtonRounded, ButtonVariant, ButtonVariants},
};

use crate::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement, Interactivity,
    IntoElement, ParentElement, RenderOnce, SharedString, StyleRefinement, Styled, Window,
    tooltip::{HoverTooltipSpec, extract_layout_participation, hover_tooltip_host},
};

/// Launcher button control backed by GPUI Kit with toggleable, centered hover tooltips.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    inner: KitButton,
    tooltip: Option<SharedString>,
    tooltip_placement: Option<Placement>,
    tooltip_show_delay: Option<Duration>,
    hover_tooltip_enabled: bool,
}

impl From<Button> for AnyElement {
    fn from(button: Button) -> Self {
        button.into_any_element()
    }
}

impl Button {
    /// New button identified by `id`, with hover tooltips enabled by default when configured.
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        Self {
            id: id.clone(),
            inner: KitButton::new(id),
            tooltip: None,
            tooltip_placement: None,
            tooltip_show_delay: None,
            hover_tooltip_enabled: true,
        }
    }

    /// Accessibility role override for this button.
    pub fn role(mut self, role: impl Into<RoleOverride>) -> Self {
        self.inner = self.inner.role(role);
        self
    }

    /// Outline border styling around the button surface.
    pub fn outline(mut self) -> Self {
        self.inner = self.inner.outline();
        self
    }

    /// Corner rounding applied to the button.
    pub fn rounded(mut self, rounded: impl Into<ButtonRounded>) -> Self {
        self.inner = self.inner.rounded(rounded);
        self
    }

    /// Visible text inside the button; omitting it keeps icon-only mode.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.inner = self.inner.label(label);
        self
    }

    /// Developer-assigned identifier exposed to accessibility clients.
    pub fn accessibility_id(mut self, id: impl Into<SharedString>) -> Self {
        self.inner = self.inner.accessibility_id(id);
        self
    }

    /// Screen reader name announced when the visible content is not descriptive.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.inner = self.inner.accessibility_label(label);
        self
    }

    /// Leading icon shown inside the button.
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.inner = self.inner.icon(icon.into());
        self
    }

    /// Tooltip text displayed on hover when [`Self::hover_tooltip`] is enabled.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Preferred side for the hover tooltip, flipping when space is constrained.
    pub fn tooltip_placement(mut self, placement: Placement) -> Self {
        self.tooltip_placement = Some(placement);
        self
    }

    /// Duration the pointer must rest on the button before the hover tooltip appears.
    pub fn tooltip_show_delay(mut self, delay: Duration) -> Self {
        self.tooltip_show_delay = Some(delay);
        self
    }

    /// Visibility toggle for the hover tooltip on this button; defaults to `true`.
    pub fn hover_tooltip(mut self, enabled: bool) -> Self {
        self.hover_tooltip_enabled = enabled;
        self
    }

    /// Busy state flag that shows the loading indicator and blocks pointer input.
    pub fn loading(mut self, loading: bool) -> Self {
        self.inner = self.inner.loading(loading);
        self
    }

    /// Tighter padding layout for dense toolbars.
    pub fn compact(mut self) -> Self {
        self.inner = self.inner.compact();
        self
    }

    /// Pointer click handler attached to the button.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.inner = self.inner.on_click(handler);
        self
    }

    /// Pointer hover callback reporting when the cursor enters or leaves.
    pub fn on_hover(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.inner = self.inner.on_hover(handler);
        self
    }

    /// Custom icon displayed while [`Self::loading`] is active.
    pub fn loading_icon(mut self, icon: impl Into<Icon>) -> Self {
        self.inner = self.inner.loading_icon(icon);
        self
    }

    /// Caller-owned focus handle synchronized with focus navigation and rings.
    pub fn track_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.inner = self.inner.track_focus(focus_handle);
        self
    }

    /// Keyboard tab order index for focus traversal.
    pub fn tab_index(mut self, tab_index: isize) -> Self {
        self.inner = self.inner.tab_index(tab_index);
        self
    }

    /// Participation flag in Tab key focus traversal.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.inner = self.inner.tab_stop(tab_stop);
        self
    }

    /// Trailing dropdown caret indicator flag.
    pub fn dropdown_caret(mut self, dropdown_caret: bool) -> Self {
        self.inner = self.inner.dropdown_caret(dropdown_caret);
        self
    }

    /// Assistive pressed-state metadata for toggle buttons.
    pub fn toggled(mut self, toggled: bool) -> Self {
        self.inner = self.inner.toggled(toggled);
        self
    }
}

impl Disableable for Button {
    fn disabled(mut self, disabled: bool) -> Self {
        self.inner = self.inner.disabled(disabled);
        self
    }
}

impl FocusableExt for Button {
    fn focus_ring(mut self, enabled: bool) -> Self {
        self.inner = self.inner.focus_ring(enabled);
        self
    }

    fn is_focus_ring_enabled(&self) -> bool {
        self.inner.is_focus_ring_enabled()
    }
}

impl Selectable for Button {
    fn selected(mut self, selected: bool) -> Self {
        self.inner = self.inner.selected(selected);
        self
    }

    fn is_selected(&self) -> bool {
        self.inner.is_selected()
    }

    fn open(mut self, open: bool) -> Self {
        self.inner = self.inner.open(open);
        self
    }

    fn is_open(&self) -> bool {
        self.inner.is_open()
    }
}

impl Sizable for Button {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.inner = self.inner.with_size(size);
        self
    }

    fn prepare_for_toolbar(mut self) -> Self {
        self.inner = self.inner.prepare_for_toolbar();
        self
    }
}

impl ButtonVariants for Button {
    fn with_variant(mut self, variant: ButtonVariant) -> Self {
        self.inner = self.inner.with_variant(variant);
        self
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl ParentElement for Button {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(elements);
    }
}

impl InteractiveElement for Button {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl RenderOnce for Button {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !self.hover_tooltip_enabled {
            return self.inner.into_any_element();
        }
        let Some(tooltip) = self.tooltip else {
            return self.inner.into_any_element();
        };
        let layout_style = extract_layout_participation(self.inner.style());
        hover_tooltip_host(
            (self.id, "hover-tooltip").into(),
            self.inner.into_any_element(),
            layout_style,
            HoverTooltipSpec {
                tooltip,
                placement: self.tooltip_placement,
                show_delay: self.tooltip_show_delay,
            },
            window,
            cx,
        )
    }
}
