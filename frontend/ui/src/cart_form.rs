// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use gpui_kit::base::LogicalStyledExt;

use crate::cart::{
    ROW_VERSION_LINE, ROW_VERSION_TEXT, SELECTOR_HEIGHT, SELECTOR_INSET, SELECTOR_RADIUS,
    selector_body,
};
use crate::{
    ActiveTheme, App, Button, Div, ElementId, Hsla, Icon, IconName, IntoElement, Palette,
    ParentElement, SharedString, Styled, cart_caption, div, h_flex, rems, rgb, secondary_button,
    tokens::{self, list},
    v_flex,
};

const FIELD_GAP: crate::Rems = rems(0.5);
const VALUE_WIDTH: crate::Rems = rems(9.375);

/// Stacks a caption over one form control at the available panel width.
pub fn cart_field(label: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .w_full()
        .gap(tokens::COMPACT_INLINE_GAP)
        .child(cart_caption(label, cx))
        .child(div().w_full().child(control))
}

/// A dropdown trigger with a value, supporting detail and trailing chevron.
pub fn cart_field_trigger(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    detail: Option<SharedString>,
    disabled: bool,
    cx: &App,
) -> Button {
    let value = value.into();
    let supporting = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(list::META_TEXT)
        .line_height(list::META_LINE)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(cx.theme().muted_foreground)
        .children(detail);
    secondary_button(id, disabled, cx)
        .accessibility_label(value.clone())
        .w_full()
        .h(tokens::CONTROL_HEIGHT)
        .rounded(tokens::CONTROL_RADIUS)
        .ps(tokens::BUTTON_START, cx)
        .pe(SELECTOR_INSET, cx)
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(FIELD_GAP)
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(VALUE_WIDTH)
                        .truncate()
                        .text_size(tokens::SELECT_TEXT)
                        .line_height(tokens::SELECT_LINE)
                        .font_weight(tokens::SELECT_WEIGHT)
                        .text_color(cx.theme().foreground)
                        .child(value),
                )
                .child(supporting)
                .child(
                    Icon::new(IconName::ChevronDown)
                        .size(tokens::SELECT_CHEVRON_SIZE)
                        .text_color(rgb(Palette::current(cx).colors().icon_button_foreground)),
                ),
        )
}

/// Summarizes the selected pack and gives its clear action a separate hit target.
pub fn cart_pack_summary(
    art: impl IntoElement,
    name: impl Into<SharedString>,
    meta: impl IntoElement,
    clear: Option<Button>,
    cx: &App,
) -> Div {
    h_flex()
        .w_full()
        .h(SELECTOR_HEIGHT)
        .rounded(SELECTOR_RADIUS)
        .bg(cx.theme().secondary)
        .ps(SELECTOR_INSET, cx)
        .pe(SELECTOR_INSET, cx)
        .child(selector_body(
            art,
            name,
            meta,
            div().children(clear).flex_shrink_0(),
            cx,
        ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoteTone {
    Muted,
    Accent,
    Danger,
    Success,
}

impl NoteTone {
    fn color(self, cx: &App) -> Hsla {
        match self {
            Self::Muted => cx.theme().muted_foreground,
            Self::Accent => rgb(Palette::current(cx).colors().accent_text).into(),
            Self::Danger => rgb(tokens::PROGRESS_ERROR).into(),
            Self::Success => rgb(tokens::PROGRESS_SUCCESS).into(),
        }
    }
}

/// Shows a wrapping note beneath a field, with an optional leading status icon.
pub fn cart_note(
    text: impl Into<SharedString>,
    tone: NoteTone,
    icon: Option<Icon>,
    cx: &App,
) -> Div {
    let tone = tone.color(cx);
    h_flex()
        .w_full()
        .min_w_0()
        .items_start()
        .gap(list::META_GAP)
        .text_size(list::META_TEXT)
        .line_height(list::META_LINE)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(tone)
        .children(icon.map(|icon| {
            div()
                .mt_0p5()
                .flex_shrink_0()
                .child(icon.size(list::META_ICON).text_color(tone))
        }))
        .child(div().min_w_0().child(text.into()))
}

/// Shows the secondary line of a progress row in the selected status color.
pub fn cart_row_status(text: impl Into<SharedString>, tone: NoteTone, cx: &App) -> Div {
    div()
        .truncate()
        .text_size(ROW_VERSION_TEXT)
        .line_height(ROW_VERSION_LINE)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(tone.color(cx))
        .child(text.into())
}

/// Explains what a currently empty panel list will contain.
pub fn cart_hint(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .p_4()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
