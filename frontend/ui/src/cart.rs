// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Ardot's install list panel beside the catalog: the destination selector,
//! the list header and its rows. The caller owns the list and its actions.

use gpui_kit::{base::LogicalStyledExt, component::button::ButtonCustomVariant};

use crate::{
    ActiveTheme, App, BoxShadow, Button, ButtonVariants, Disableable, Div, ElementId, Icon,
    IconName, InteractiveElement, Palette, ParentElement, SharedString, Sizable, Size, Stateful,
    Styled, div, h_flex, point, px, rgb, rgba,
    tokens::{self, list},
    v_flex,
};

mod form;
pub use form::{
    NoteTone, cart_field, cart_field_trigger, cart_hint, cart_note, cart_pack_summary,
    cart_row_status,
};

const PANEL_WIDTH: crate::Pixels = px(300.);
const SECTION_TOP: crate::Pixels = px(16.);
const SECTION_INSET: crate::Pixels = px(16.);
const SECTION_BOTTOM: crate::Pixels = px(14.);
const SECTION_GAP: crate::Pixels = px(12.);
const SELECTOR_HEIGHT: crate::Pixels = px(60.);
const SELECTOR_RADIUS: crate::Pixels = px(12.);
const SELECTOR_INSET: crate::Pixels = px(10.);
const SELECTOR_ART: crate::Pixels = px(40.);
const HEADER_HEIGHT: crate::Pixels = px(44.);
const ROW_HEIGHT: crate::Pixels = px(52.);
const PROGRESS_ROW_HEIGHT: crate::Pixels = px(64.);
const ROW_START: crate::Pixels = px(16.);
const ROW_END: crate::Pixels = px(14.);
const ROW_GAP: crate::Pixels = px(10.);
const ROW_ART: crate::Pixels = px(32.);
const ROW_ART_RADIUS: crate::Pixels = px(8.);
const ROW_NAME_TEXT: crate::Pixels = px(13.);
const ROW_NAME_LINE: crate::Pixels = px(18.);
const ROW_VERSION_TEXT: crate::Pixels = px(11.);
const ROW_VERSION_LINE: crate::Pixels = px(14.);
const REMOVE_SIZE: crate::Pixels = px(24.);
const REMOVE_RADIUS: crate::Pixels = px(7.);
const REMOVE_ICON: crate::Pixels = px(14.);
const META_GAP: crate::Pixels = px(6.);
const META_MARK: crate::Pixels = px(13.);
const TITLE_TEXT: crate::Pixels = px(13.);
const TITLE_LINE: crate::Pixels = px(20.);
const HEADER_ACTION_HEIGHT: crate::Pixels = px(24.);
const HEADER_ACTION_GAP: crate::Pixels = px(5.);
const HEADER_ACTION_INSET: crate::Pixels = px(4.);
/// Kit draws a button's icon at this fraction of the button's custom size.
const KIT_ICON_SCALE: f32 = 0.75;

fn hairline(color: u32, x: crate::Pixels, y: crate::Pixels) -> BoxShadow {
    BoxShadow {
        color: rgba(color).into(),
        offset: point(x, y),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: true,
    }
}

/// Builds the 300px panel with a hairline along its start edge.
pub fn cart_panel(cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    v_flex()
        .w(PANEL_WIDTH)
        .flex_shrink_0()
        .bg(rgb(colors.toolbar))
        .shadow(vec![hairline(colors.menu_separator, px(1.), px(0.))])
}

/// Builds the panel's top section for the destination, search and install actions.
pub fn cart_section() -> Div {
    v_flex()
        .w_full()
        .gap(SECTION_GAP)
        .pt(SECTION_TOP)
        .px(SECTION_INSET)
        .pb(SECTION_BOTTOM)
}

/// Builds the small caption above the destination selector.
pub fn cart_caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(list::META_TEXT)
        .line_height(list::META_LINE)
        .font_weight(tokens::SELECT_WEIGHT)
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Builds the selector's loader mark, loader name and game version line.
pub fn cart_instance_meta(
    kind: &str,
    loader: impl Into<SharedString>,
    version: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let mark =
        crate::LoaderMark::for_kind(kind).map(|mark| crate::loader_mark(mark, META_MARK, cx));
    h_flex()
        .min_w_0()
        .gap(META_GAP)
        .text_size(list::META_TEXT)
        .line_height(list::META_LINE)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(rgb(Palette::current(cx).colors().icon_button_foreground))
        .children(mark)
        .child(div().flex_shrink_0().child(loader.into()))
        .child(div().min_w_0().truncate().child(version.into()))
}

/// Builds the destination trigger with the instance art, name and meta line.
pub fn cart_instance_selector(
    id: impl Into<ElementId>,
    art: impl crate::IntoElement,
    name: impl Into<SharedString>,
    meta: impl crate::IntoElement,
    cx: &App,
) -> Button {
    let colors = Palette::current(cx).colors();
    let tone = rgb(colors.icon_button_foreground);
    crate::secondary_button(id, false, cx)
        .w_full()
        .h(SELECTOR_HEIGHT)
        .rounded(SELECTOR_RADIUS)
        .ps(SELECTOR_INSET, cx)
        .pe(SELECTOR_INSET, cx)
        .child(selector_body(
            art,
            name,
            meta,
            Icon::new(IconName::ChevronDown)
                .size(tokens::SEGMENT_ICON_SIZE)
                .text_color(tone),
            cx,
        ))
}

fn selector_body(
    art: impl crate::IntoElement,
    name: impl Into<SharedString>,
    meta: impl crate::IntoElement,
    trailing: impl crate::IntoElement,
    cx: &App,
) -> Div {
    let well = crate::list_art(crate::ListRowKind::Content, cx)
        .size(SELECTOR_ART)
        .child(art);
    let text = v_flex()
        .flex_1()
        .min_w_0()
        .gap_0p5()
        .child(
            div()
                .truncate()
                .text_size(list::TITLE_TEXT)
                .font_weight(tokens::ACTION_WEIGHT)
                .child(name.into()),
        )
        .child(meta);
    h_flex()
        .w_full()
        .gap(ROW_GAP)
        .child(well)
        .child(text)
        .child(trailing)
}

/// Builds the list area under the top section.
pub fn cart_list(cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    v_flex()
        .w_full()
        .flex_1()
        .bg(cx.theme().background)
        .shadow(vec![hairline(colors.menu_separator, px(0.), px(1.))])
}

/// Builds the list header; the caller fills the selection and removal groups.
pub fn cart_list_header() -> Div {
    h_flex()
        .w_full()
        .h(HEADER_HEIGHT)
        .pl(ROW_START)
        .pr(ROW_END)
        .justify_between()
}

/// Builds the list header's title beside its selection checkbox.
pub fn cart_list_title(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(TITLE_TEXT)
        .line_height(TITLE_LINE)
        .font_weight(tokens::ACTION_WEIGHT)
        .text_color(cx.theme().foreground)
        .child(text.into())
}

/// Builds the header's quiet text action with a leading trash icon.
pub fn cart_header_action(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    cx: &App,
) -> Button {
    let colors = Palette::current(cx).colors();
    let hover = rgba(colors.icon_button_hover).into();
    let style = ButtonCustomVariant::new(cx)
        .foreground(cx.theme().muted_foreground)
        .hover(hover)
        .active(hover);
    Button::new(id)
        .custom(style)
        .disabled(disabled)
        .with_size(Size::Size(REMOVE_ICON * KIT_ICON_SCALE.recip()))
        .h(HEADER_ACTION_HEIGHT)
        .gap(HEADER_ACTION_GAP)
        .ps(HEADER_ACTION_INSET, cx)
        .pe(HEADER_ACTION_INSET, cx)
        .rounded(REMOVE_RADIUS)
        .icon(IconName::Delete)
        .text_size(list::META_TEXT)
        .line_height(list::META_LINE)
        .font_weight(tokens::SELECT_WEIGHT)
        .label(label.into())
}

/// Builds the install action that fills the width of the panel's action row.
pub fn cart_install_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    cx: &App,
) -> Button {
    crate::prepend_icon_button(id, crate::DesignIcon::Download, disabled, cx)
        .flex_1()
        .h(tokens::COMPACT_BUTTON_HEIGHT)
        .rounded(tokens::SMALL_BUTTON_RADIUS)
        .label(label.into())
}

/// Builds a list row whose fill alternates by `index` like the catalog rows.
pub fn cart_row(id: impl Into<ElementId>, index: usize, cx: &App) -> Stateful<Div> {
    let colors = Palette::current(cx).list_colors();
    let fill = if index.is_multiple_of(2) {
        colors.odd
    } else {
        colors.even
    };
    h_flex()
        .id(id)
        .w_full()
        .h(ROW_HEIGHT)
        .flex_shrink_0()
        .pl(ROW_START)
        .pr(ROW_END)
        .gap(ROW_GAP)
        .bg(rgb(fill))
}

/// Fits a progress bar and its status beneath the row name.
pub fn cart_progress_row(id: impl Into<ElementId>, index: usize, cx: &App) -> Stateful<Div> {
    cart_row(id, index, cx)
        .h(PROGRESS_ROW_HEIGHT)
        .items_center()
}

/// Builds the 32px art well of a list row.
pub fn cart_art(cx: &App) -> Div {
    crate::list_art(crate::ListRowKind::Content, cx)
        .size(ROW_ART)
        .rounded(ROW_ART_RADIUS)
}

/// Builds a row's name line, which may carry a badge, above its version.
pub fn cart_row_text(name: Div, version: impl Into<SharedString>, cx: &App) -> Div {
    v_flex().flex_1().min_w_0().gap_0p5().child(name).child(
        div()
            .truncate()
            .text_size(ROW_VERSION_TEXT)
            .line_height(ROW_VERSION_LINE)
            .font_weight(tokens::INPUT_WEIGHT)
            .text_color(cx.theme().muted_foreground)
            .child(version.into()),
    )
}

/// Builds the name line of a list row; append a badge for dependencies.
pub fn cart_row_name(name: impl Into<SharedString>, cx: &App) -> Div {
    h_flex().min_w_0().gap_1p5().child(
        div()
            .min_w_0()
            .truncate()
            .text_size(ROW_NAME_TEXT)
            .line_height(ROW_NAME_LINE)
            .font_weight(tokens::ACTION_WEIGHT)
            .text_color(cx.theme().foreground)
            .child(name.into()),
    )
}

/// Builds a row's quiet remove action.
pub fn cart_remove_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Button {
    let colors = Palette::current(cx).colors();
    let hover = rgba(colors.icon_button_hover).into();
    let style = ButtonCustomVariant::new(cx)
        .foreground(cx.theme().muted_foreground)
        .hover(hover)
        .active(hover);
    let label = label.into();
    Button::new(id)
        .custom(style)
        .with_size(Size::Size(REMOVE_ICON * KIT_ICON_SCALE.recip()))
        .size(REMOVE_SIZE)
        .rounded(REMOVE_RADIUS)
        .icon(IconName::Close)
        .accessibility_label(label.clone())
        .tooltip(label)
}

#[cfg(test)]
#[path = "../../../tests/frontend/ui/src/cart.rs"]
mod tests;
