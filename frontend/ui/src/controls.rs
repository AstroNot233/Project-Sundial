// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Axolotl presentations of native Kit controls. Callers retain the component's
//! normal events, accessibility, and state ownership.

use gpui_kit::{
    base::LogicalStyledExt,
    component::{Selectable, button::ButtonCustomVariant},
};

use crate::{
    ActiveTheme, App, Button, ButtonVariants, Disableable, ElementId, Entity, Icon, Input,
    InputState, Palette, Select, SelectDelegate, SelectItem, SelectState, SharedString, Sizable,
    Styled, Tab, TabBar, rgb, rgba, tokens,
};

/// Builds the filled action button for the primary action in a decision area.
pub fn primary_button(id: impl Into<ElementId>, disabled: bool, cx: &App) -> Button {
    let colors = Palette::current(cx).colors();
    let button = shape_action(Button::new(id).primary(), disabled, cx);
    if disabled {
        button
    } else {
        button.shadow(colors.primary_elevation())
    }
}

/// Builds the neutral action button for toolbars and dialogs.
pub fn secondary_button(id: impl Into<ElementId>, disabled: bool, cx: &App) -> Button {
    let colors = Palette::current(cx).colors();
    let button = shape_action(Button::new(id).secondary(), disabled, cx);
    if disabled {
        button
    } else {
        button.shadow(colors.secondary_elevation())
    }
}

/// Builds the shorter neutral action button used in compact instance rows.
pub fn compact_secondary_button(id: impl Into<ElementId>, disabled: bool, cx: &App) -> Button {
    secondary_button(id, disabled, cx).h(tokens::COMPACT_BUTTON_HEIGHT)
}

/// Builds a primary action with a leading icon followed by its label.
pub fn prepend_icon_button(
    id: impl Into<ElementId>,
    icon: impl Into<Icon>,
    disabled: bool,
    cx: &App,
) -> Button {
    primary_button(id, disabled, cx).icon(icon.into())
}

/// Builds an action with a soft accent fill instead of a solid primary fill.
pub fn tonal_button(id: impl Into<ElementId>, disabled: bool, cx: &App) -> Button {
    let theme = cx.theme();
    let primary = theme.primary;
    let style = ButtonCustomVariant::new(cx)
        .color(primary)
        .hover(primary.opacity(0.28))
        .active(primary.opacity(0.36));
    shape_action(Button::new(id).custom(style), disabled, cx)
}

/// Builds an action with an accented border and a low-emphasis fill.
pub fn outlined_button(id: impl Into<ElementId>, disabled: bool, cx: &App) -> Button {
    shape_action(Button::new(id).primary().outline(), disabled, cx)
}

/// Builds the square button for an outline icon. The caller owns selection.
pub fn square_icon_button(
    id: impl Into<ElementId>,
    icon: impl Into<Icon>,
    label: impl Into<SharedString>,
    selected: bool,
    cx: &App,
) -> Button {
    let colors = Palette::current(cx).colors();
    let hover = rgba(colors.icon_button_hover).into();
    let (foreground, active) = if selected {
        (cx.theme().primary, rgb(colors.icon_button_selected).into())
    } else {
        (rgb(colors.icon_button_foreground).into(), hover)
    };
    let style = ButtonCustomVariant::new(cx)
        .foreground(foreground)
        .hover(hover)
        .active(active);
    let label = label.into();
    Button::new(id)
        .custom(style)
        .selected(selected)
        .toggled(selected)
        .rounded(tokens::CONTROL_RADIUS)
        .w(tokens::CONTROL_HEIGHT)
        .h(tokens::CONTROL_HEIGHT)
        .icon(icon.into())
        .accessibility_label(label.clone())
        .tooltip(label)
}

fn shape_action(button: Button, disabled: bool, cx: &App) -> Button {
    button
        .disabled(disabled)
        .h(tokens::CONTROL_HEIGHT)
        .ps(tokens::BUTTON_START, cx)
        .pe(tokens::BUTTON_END, cx)
        .rounded(tokens::CONTROL_RADIUS)
        .font_weight(tokens::ACTION_WEIGHT)
}

/// Builds a recessed single-line field around an existing editor state.
pub fn text_input(state: &Entity<InputState>, disabled: bool, cx: &App) -> Input {
    let colors = Palette::current(cx).colors();
    let input = Styled::h(Input::new(state).disabled(disabled), tokens::CONTROL_HEIGHT)
        .ps(tokens::INPUT_START, cx)
        .pe(tokens::INPUT_END, cx)
        .gap(tokens::INPUT_GAP)
        .rounded(tokens::CONTROL_RADIUS)
        .text_size(tokens::CONTROL_TEXT)
        .line_height(tokens::CONTROL_LINE)
        .font_weight(tokens::INPUT_WEIGHT);
    if disabled {
        input
    } else {
        input
            .bg(colors.recessed())
            .shadow(colors.recessed_elevation())
    }
}

/// Builds a compact picker trigger; the caller controls its width and menu state.
pub fn compact_select<D>(state: &Entity<SelectState<D>>, disabled: bool, cx: &App) -> Select<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: Clone + PartialEq,
{
    let select = Select::new(state)
        .disabled(disabled)
        .small()
        .h(tokens::SELECT_HEIGHT)
        .ps(tokens::SELECT_START, cx)
        .pe(tokens::SELECT_END, cx)
        .rounded(tokens::CONTROL_RADIUS)
        .text_size(tokens::SELECT_TEXT)
        .line_height(tokens::SELECT_LINE)
        .font_weight(tokens::SELECT_WEIGHT);
    if disabled {
        select
    } else {
        select
            .bg(cx.theme().tokens.secondary)
            .shadow(Palette::current(cx).colors().secondary_elevation())
    }
}

/// Builds a row of folder tabs for switching between content views.
pub fn folder_tabs(id: impl Into<ElementId>, cx: &App) -> TabBar {
    TabBar::new(id)
        .folder()
        .min_h(tokens::TAB_BAR_HEIGHT)
        .items_end()
        .font_weight(tokens::ACTION_WEIGHT)
        .bg(cx.theme().transparent)
}

/// Builds a labeled folder tab with its design minimum height.
pub fn folder_tab(label: impl Into<crate::SharedString>) -> Tab {
    Tab::new().label(label).min_h(tokens::TAB_HEIGHT)
}
