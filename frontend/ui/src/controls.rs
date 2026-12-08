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
    Input, InputState, Palette, Pixels, Select, SelectDelegate, SelectItem, SelectState,
    SharedString, Sizable, Size, Styled, px, rgb, rgba, tokens,
};

const LAUNCH_ICON: Pixels = px(14.);
const LAUNCH_SMALL_ICON: Pixels = px(13.);
const LAUNCH_SMALL_GAP: Pixels = px(5.);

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
    let button = shape_action(Button::new(id).secondary(), disabled, cx)
        .font_weight(tokens::SELECT_WEIGHT)
        .icon_color(rgb(colors.icon_button_foreground));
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
                .content_gap(LAUNCH_SMALL_GAP)
        })
        .icon_size(if compact {
            LAUNCH_SMALL_ICON
        } else {
            LAUNCH_ICON
        })
        .icon(IconName::Play)
}

/// Builds an add action for a row or its disabled confirmation once added.
pub fn add_button(id: impl Into<ElementId>, emphasized: bool, added: bool, cx: &App) -> Button {
    action_with_emphasis(id, emphasized && !added, added, cx)
        .font_weight(if added {
            tokens::SELECT_WEIGHT
        } else {
            tokens::ACTION_WEIGHT
        })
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
        // Launch and add actions draw their icon in the label's color.
        secondary_button(id, disabled, cx)
            .font_weight(tokens::ACTION_WEIGHT)
            .icon_color(cx.theme().foreground)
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
    let fill: crate::Hsla = rgb(Palette::current(cx).colors().accent_soft).into();
    // Kit paints a custom variant's color at a fraction of its strength at rest.
    shape_action(Button::new(id).custom(soft_variant(cx)), disabled, cx)
        .bg(fill)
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
    // Kit paints a custom variant's color at a fraction of its strength at rest.
    shape_action(Button::new(id).small().custom(style), false, cx)
        .bg(fill)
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
            .foreground(cx.theme().muted_foreground)
            .hover(hover)
            .active(hover)
    };
    icon_action(
        Button::new(id).custom(style),
        icon,
        label,
        (tokens::COMPACT_BUTTON_HEIGHT, tokens::MENU_ICON_SIZE),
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
    let colors = Palette::current(cx).colors();
    let icon = icon.into().text_color(rgb(colors.icon_button_foreground));
    icon_action(
        secondary_button(id, false, cx),
        icon,
        label,
        (side, tokens::SEGMENT_ICON_SIZE),
        cx,
    )
}

/// Kit draws a button's icon at this fraction of the button's custom size.
const KIT_ICON_SCALE: f32 = 0.75;

fn icon_action(
    button: Button,
    icon: impl Into<Icon>,
    label: impl Into<SharedString>,
    (side, glyph): (Pixels, Pixels),
    cx: &App,
) -> Button {
    let label = label.into();
    button
        .with_size(Size::Size(glyph * KIT_ICON_SCALE.recip()))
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
        .line_height(tokens::CONTROL_LINE)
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

/// Builds a filter action that is applied, drawn as an accent pill.
pub fn active_filter_button(id: impl Into<ElementId>, icon: impl Into<Icon>, cx: &App) -> Button {
    let colors = Palette::current(cx).colors();
    let fill: crate::Hsla = rgb(colors.accent_soft).into();
    // Kit paints a custom variant's color at a fraction of its strength at rest.
    Button::new(id)
        .custom(soft_variant(cx))
        .small()
        .bg(fill)
        .h(tokens::SELECT_HEIGHT)
        .ps(tokens::SELECT_END, cx)
        .pe(tokens::SELECT_START, cx)
        .rounded(tokens::CONTROL_RADIUS)
        .text_size(tokens::SELECT_TEXT)
        .line_height(tokens::SELECT_LINE)
        .font_weight(tokens::SELECT_WEIGHT)
        .shadow(colors.selected_chip_elevation())
        .icon(icon.into().text_color(rgb(colors.accent_text)))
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
