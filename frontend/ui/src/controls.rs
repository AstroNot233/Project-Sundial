// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Axolotl presentations of native Kit controls. Callers retain the component's
//! normal events, accessibility, and state ownership.

use gpui_kit::{
    base::LogicalStyledExt,
    component::{Colorize, Selectable, button::ButtonCustomVariant},
    prelude::FluentBuilder,
};

use crate::{
    ActiveTheme, App, Button, ButtonVariants, Disableable, ElementId, Entity, Icon, IconName,
    Input, InputState, Palette, ParentElement, Pixels, Select, SelectDelegate, SelectItem,
    SelectState, SharedString, Sizable, Size, Styled, Tab, TabBar, px, rgb, rgba, tokens,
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
    let button =
        shape_action(Button::new(id).secondary(), disabled, cx).font_weight(tokens::SELECT_WEIGHT);
    if disabled {
        button
    } else {
        button.shadow(colors.secondary_elevation())
    }
}

/// Builds the shorter neutral action button used in compact instance rows.
pub fn compact_secondary_button(id: impl Into<ElementId>, disabled: bool, cx: &App) -> Button {
    secondary_button(id, disabled, cx)
        .small()
        .h(tokens::SMALL_BUTTON_HEIGHT)
        .rounded(tokens::SMALL_BUTTON_RADIUS)
        .ps(tokens::SELECT_START, cx)
        .pe(tokens::BUTTON_START, cx)
        .font_weight(tokens::ACTION_WEIGHT)
}

/// Builds a launch action in the normal or compact row density.
pub fn launch_button(
    id: impl Into<ElementId>,
    emphasized: bool,
    compact: bool,
    disabled: bool,
    cx: &App,
) -> Button {
    action_with_emphasis(id, emphasized, disabled, cx)
        .h(if compact {
            tokens::SMALL_BUTTON_HEIGHT
        } else {
            tokens::COMPACT_BUTTON_HEIGHT
        })
        .when(compact, |button| {
            button
                .small()
                .rounded(tokens::SMALL_BUTTON_RADIUS)
                .ps(tokens::SELECT_START, cx)
                .pe(tokens::BUTTON_START, cx)
        })
        .icon(IconName::Play)
}

/// Builds an add action for a row or its disabled confirmation once added.
pub fn add_button(id: impl Into<ElementId>, emphasized: bool, added: bool, cx: &App) -> Button {
    action_with_emphasis(id, emphasized && !added, added, cx)
        .small()
        .h(tokens::SELECT_HEIGHT)
        .icon(if added {
            IconName::Check
        } else {
            IconName::Plus
        })
}

/// Builds the prominent play action for a single focused instance.
pub fn play_button(id: impl Into<ElementId>, disabled: bool, cx: &App) -> Button {
    primary_button(id, disabled, cx)
        .large()
        .h(tokens::PLAY_BUTTON_HEIGHT)
        .min_w(tokens::PLAY_BUTTON_WIDTH)
        .rounded(tokens::PLAY_BUTTON_RADIUS)
        .icon(IconName::Play)
}

fn action_with_emphasis(
    id: impl Into<ElementId>,
    emphasized: bool,
    disabled: bool,
    cx: &App,
) -> Button {
    if emphasized {
        primary_button(id, disabled, cx)
    } else {
        secondary_button(id, disabled, cx).font_weight(tokens::ACTION_WEIGHT)
    }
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
    shape_action(Button::new(id).custom(soft_variant(cx)), disabled, cx)
        .font_weight(tokens::SELECT_WEIGHT)
}

fn soft_variant(cx: &App) -> ButtonCustomVariant {
    let colors = Palette::current(cx).colors();
    let fill: crate::Hsla = rgb(colors.accent_soft).into();
    ButtonCustomVariant::new(cx)
        .color(fill)
        .foreground(rgb(colors.accent_text).into())
        .hover(fill.mix_oklab(cx.theme().background, 0.2))
        .active(fill)
}

/// Builds the translucent button for controls floating over page content.
pub fn glass_button(id: impl Into<ElementId>, cx: &App) -> Button {
    let colors = Palette::current(cx).colors();
    let fill = rgba(colors.glass).into();
    let style = ButtonCustomVariant::new(cx)
        .color(fill)
        .foreground(cx.theme().foreground)
        .hover(cx.theme().secondary)
        .active(fill);
    shape_action(Button::new(id).small().custom(style), false, cx)
        .h(tokens::GLASS_HEIGHT)
        .rounded(tokens::GLASS_RADIUS)
        .shadow(colors.glass_elevation())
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
    let style = if selected {
        soft_variant(cx)
    } else {
        ButtonCustomVariant::new(cx)
            .foreground(rgb(colors.icon_button_foreground).into())
            .hover(hover)
            .active(hover)
    };
    icon_action(
        Button::new(id).custom(style),
        icon,
        label,
        tokens::COMPACT_BUTTON_HEIGHT,
        cx,
    )
    .selected(selected)
    .toggled(selected)
}

/// Builds a neutral filled icon action at the normal or small density.
pub fn filled_icon_button(
    id: impl Into<ElementId>,
    icon: impl Into<Icon>,
    label: impl Into<SharedString>,
    compact: bool,
    cx: &App,
) -> Button {
    let side = if compact {
        tokens::SMALL_BUTTON_HEIGHT
    } else {
        tokens::COMPACT_BUTTON_HEIGHT
    };
    icon_action(secondary_button(id, false, cx), icon, label, side, cx)
}

fn icon_action(
    button: Button,
    icon: impl Into<Icon>,
    label: impl Into<SharedString>,
    side: Pixels,
    cx: &App,
) -> Button {
    let label = label.into();
    button
        .with_size(Size::Size(px(20.)))
        .rounded(tokens::SMALL_BUTTON_RADIUS)
        .size(side)
        .ps(px(0.), cx)
        .pe(px(0.), cx)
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
        .font_weight(tokens::INPUT_WEIGHT)
        .border_color(cx.theme().transparent);
    if disabled {
        input
    } else {
        input
            .bg(colors.recessed())
            .shadow(colors.recessed_elevation())
    }
}

/// Builds a search field with a leading search icon and the toolbar or compact height.
pub fn search_input(state: &Entity<InputState>, compact: bool, disabled: bool, cx: &App) -> Input {
    let (height, text, icon) = if compact {
        (
            tokens::COMPACT_BUTTON_HEIGHT,
            tokens::SELECT_TEXT,
            tokens::MENU_SEARCH_ICON_SIZE,
        )
    } else {
        (
            tokens::CONTROL_HEIGHT,
            tokens::CONTROL_TEXT,
            tokens::MENU_ICON_SIZE,
        )
    };
    Styled::h(text_input(state, disabled, cx), height)
        .text_size(text)
        .prefix(
            Icon::new(IconName::Search)
                .size(icon)
                .text_color(cx.theme().muted_foreground),
        )
}

/// Builds a compact picker trigger; the caller controls its width and menu state.
pub fn compact_select<D>(state: &Entity<SelectState<D>>, disabled: bool, cx: &App) -> Select<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: Clone + PartialEq,
{
    styled_select(state, false, disabled, cx)
}

/// Emphasizes a select whose current value applies a filter or grouping.
pub fn active_select<D>(state: &Entity<SelectState<D>>, disabled: bool, cx: &App) -> Select<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: Clone + PartialEq,
{
    styled_select(state, true, disabled, cx)
}

fn styled_select<D>(
    state: &Entity<SelectState<D>>,
    active: bool,
    disabled: bool,
    cx: &App,
) -> Select<D>
where
    D: SelectDelegate + 'static,
    <D::Item as SelectItem>::Value: Clone + PartialEq,
{
    Select::new(state)
        .active(active)
        .disabled(disabled)
        .small()
        .h(tokens::SELECT_HEIGHT)
        .ps(tokens::SELECT_START, cx)
        .pe(tokens::SELECT_END, cx)
        .rounded(tokens::CONTROL_RADIUS)
        .text_size(tokens::SELECT_TEXT)
        .line_height(tokens::SELECT_LINE)
        .font_weight(tokens::SELECT_WEIGHT)
}

/// Builds a row of folder tabs for switching between content views.
pub fn folder_tabs(id: impl Into<ElementId>, cx: &App) -> TabBar {
    TabBar::new(id)
        .folder()
        .min_h(tokens::TAB_BAR_HEIGHT)
        .items_end()
        .font_weight(tokens::ACTION_WEIGHT)
        .rounded_t(tokens::CONTROL_RADIUS)
        .bg(rgb(Palette::current(cx).colors().toolbar))
}

/// Builds a labeled folder tab with its design minimum height.
pub fn folder_tab(label: impl Into<crate::SharedString>) -> Tab {
    Tab::new()
        .label(label)
        .min_h(tokens::TAB_HEIGHT)
        .text_size(tokens::SELECT_TEXT)
}

/// Builds an inset segmented selector with native tab navigation.
pub fn segmented_control(id: impl Into<ElementId>, cx: &App) -> TabBar {
    let colors = Palette::current(cx).colors();
    TabBar::new(id)
        .segmented()
        .small()
        .min_h(tokens::SELECT_HEIGHT)
        .p(tokens::SEGMENT_PADDING)
        .rounded(tokens::GLASS_RADIUS)
        .bg(colors.recessed())
        .shadow(colors.recessed_elevation())
}

/// Builds the icon and current caption for a segmented choice.
pub fn segmented_tab(
    icon: impl Into<Icon>,
    label: impl Into<SharedString>,
    selected: bool,
    cx: &App,
) -> Tab {
    let label = label.into();
    let tab = Tab::new().aria_label(label.clone());
    let icon = icon.into().size(tokens::SEGMENT_ICON_SIZE);
    tab.child(
        crate::h_flex()
            .flex_row_dir(cx)
            .items_center()
            .gap(tokens::COMPACT_INLINE_GAP)
            .child(icon)
            .when(selected, |row| {
                row.child(
                    crate::div()
                        .relative()
                        // Center the visible glyphs against the icon at desktop density.
                        .bottom(tokens::SEGMENT_LABEL_LIFT)
                        .text_size(tokens::SELECT_TEXT)
                        .line_height(tokens::SELECT_LINE)
                        .font_weight(tokens::SELECT_WEIGHT)
                        .child(label),
                )
            }),
    )
}

/// Builds a compact sort or filter action with a leading icon.
pub fn filter_button(id: impl Into<ElementId>, icon: impl Into<Icon>, cx: &App) -> Button {
    let colors = Palette::current(cx).colors();
    secondary_button(id, false, cx)
        .small()
        .h(tokens::SELECT_HEIGHT)
        .ps(tokens::SELECT_END, cx)
        .pe(tokens::SELECT_START, cx)
        .text_size(tokens::SELECT_TEXT)
        .line_height(tokens::SELECT_LINE)
        .icon(icon.into().text_color(rgb(colors.icon_button_foreground)))
}
