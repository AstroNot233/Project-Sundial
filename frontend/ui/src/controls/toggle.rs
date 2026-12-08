// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use gpui_kit::{
    base::{
        Checkbox, LayoutDirection, LogicalStyledExt, StyledExt as _, Switch, SwitchThumb,
        SwitchTrack, spring,
    },
    component::ThemeStyled,
    prelude::FluentBuilder,
};

use crate::{
    ActiveTheme, App, Disableable, ElementId, Hsla, Icon, IconName, IntoElement, Label, Palette,
    ParentElement, RenderOnce, SharedString, Styled, Window, div, h_flex, rgb, tokens,
};

pub use gpui_kit::base::CheckboxState;

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// A labeled switch with Quiet's track geometry and native switch semantics.
#[derive(IntoElement)]
pub struct QuietSwitch {
    id: ElementId,
    label: SharedString,
    checked: bool,
    disabled: bool,
    label_visible: bool,
    on_change: Option<ChangeHandler>,
}

impl QuietSwitch {
    /// The owner supplies the checked value again after handling a change.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            checked,
            disabled: false,
            label_visible: true,
            on_change: None,
        }
    }

    /// Keeps the label for assistive technology only, for switches inside dense rows.
    pub fn hide_label(mut self) -> Self {
        self.label_visible = false;
        self
    }

    /// Registers a callback for a requested change to the owner's value.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Disableable for QuietSwitch {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for QuietSwitch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window
            .use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let track = self.track(!self.disabled && focus.is_focused(window), window, cx);
        let caption = self
            .label_visible
            .then(|| caption(self.label.clone(), self.disabled, cx));
        Switch::new(self.id)
            .checked(self.checked)
            .disabled(self.disabled)
            .accessibility_label(self.label.clone())
            .when_some(self.on_change, |switch, handler| {
                switch.on_change(move |next, _, window, cx| handler(&next, window, cx))
            })
            .track_focus(&focus)
            .h_flex()
            .flex_row_dir(cx)
            .items_center()
            .self_start()
            .gap_2()
            .child(track)
            .children(caption)
    }
}

impl QuietSwitch {
    fn track(&self, focused: bool, window: &mut Window, cx: &mut App) -> SwitchTrack {
        let theme = cx.theme();
        let colors = Palette::current(cx).colors();
        let (track_color, thumb_color) = if self.checked {
            (theme.primary, theme.switch_thumb)
        } else {
            (theme.switch, rgb(colors.switch_off_thumb).into())
        };
        let transparent = theme.transparent;
        let target = if self.checked {
            tokens::SWITCH_WIDTH - tokens::SWITCH_THUMB - tokens::SWITCH_INSET * 2
        } else {
            crate::px(0.)
        };
        let offset = spring(
            (self.id.clone(), "thumb"),
            target,
            theme.motion_tokens().spring_move,
            window,
            cx,
        );
        let rtl = LayoutDirection::global(cx).is_rtl();
        let elevation = if self.checked {
            colors.primary_elevation()
        } else {
            colors.recessed_elevation()
        };
        SwitchTrack::new((self.id.clone(), "track"))
            .checked(self.checked)
            .disabled(self.disabled)
            .w(tokens::SWITCH_WIDTH)
            .h(tokens::SWITCH_HEIGHT)
            .rounded_full()
            .border_1()
            .border_color(transparent)
            .p(tokens::SWITCH_INSET - crate::px(1.))
            .flex_shrink_0()
            .flex()
            .when(rtl, |track| track.flex_row_reverse())
            .items_center()
            .bg(disabled_color(track_color, self.disabled))
            .when(!self.disabled, |track| track.shadow(elevation))
            .when(focused, |track| track.focus_ring_style(window, cx))
            .child(
                SwitchThumb::new(self.checked)
                    .rounded_full()
                    .size(tokens::SWITCH_THUMB)
                    .inset_s(offset, cx)
                    .bg(disabled_color(thumb_color, self.disabled)),
            )
    }
}

fn caption(label: SharedString, disabled: bool, cx: &App) -> Label {
    Label::new(label).when(disabled, |label| {
        label.text_color(cx.theme().muted_foreground)
    })
}

fn disabled_color(color: Hsla, disabled: bool) -> Hsla {
    if disabled { color.opacity(0.5) } else { color }
}

/// Builds a Quiet checkbox with checked, unchecked, and indeterminate states.
pub fn quiet_checkbox(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    state: CheckboxState,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> Checkbox {
    let label = label.into();
    let caption = Label::new(label.clone()).when(disabled, |caption| {
        caption.text_color(cx.theme().muted_foreground)
    });
    checkbox_control(id.into(), label, state, disabled, window, cx).child(caption)
}

/// Builds a Quiet checkbox whose label is announced but not drawn, for list rows.
pub fn quiet_row_checkbox(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    state: CheckboxState,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> Checkbox {
    checkbox_control(id.into(), label.into(), state, disabled, window, cx)
}

fn checkbox_control(
    id: ElementId,
    label: SharedString,
    state: CheckboxState,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> Checkbox {
    let focus = window
        .use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let colors = Palette::current(cx).colors();
    let theme = cx.theme();
    let checked = state != CheckboxState::Unchecked;
    let fill = if checked {
        theme.primary
    } else {
        colors.recessed()
    };
    let mark = theme.primary_foreground;
    let indicator = h_flex()
        .items_center()
        .justify_center()
        .size(tokens::SWITCH_THUMB)
        .flex_shrink_0()
        .rounded(tokens::CHECKBOX_RADIUS)
        .bg(disabled_color(fill, disabled))
        .when(!checked, |indicator| {
            indicator
                .border_1()
                .border_color(disabled_color(theme.muted_foreground, disabled))
                .shadow(colors.recessed_elevation())
        })
        .when(focus.is_focused(window), |indicator| {
            indicator.focus_ring_style(window, cx)
        })
        .when(state == CheckboxState::Checked, |indicator| {
            indicator.child(
                Icon::new(IconName::Check)
                    .size(tokens::TAG_TEXT)
                    .text_color(mark),
            )
        })
        .when(state == CheckboxState::Indeterminate, |indicator| {
            indicator.child(div().w_2().h_0p5().rounded_full().bg(mark))
        });
    Checkbox::new(id)
        .accessibility_label(label)
        .state(state)
        .disabled(disabled)
        .track_focus(&focus)
        .h_flex()
        .flex_row_dir(cx)
        .items_center()
        .gap_2()
        .child(indicator)
}
