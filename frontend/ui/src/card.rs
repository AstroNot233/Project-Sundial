// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Ardot's grid view cards: an instance card with a body and footer band, and
//! the card that starts a new instance. The caller fills the slots and owns
//! every interaction.

use gpui_kit::component::button::ButtonCustomVariant;

use crate::{
    ActiveTheme, App, BoxShadow, Button, ButtonVariants, Div, ElementId, Icon, IconName,
    InteractiveElement, Palette, ParentElement, SharedString, Sizable, Size, Stateful, Styled, div,
    h_flex, point, px, rgb, rgba,
    tokens::{self, list},
    v_flex,
};

const CARD_WIDTH: crate::Pixels = px(261.);
const CARD_RADIUS: crate::Pixels = px(14.);
const BODY_TOP: crate::Pixels = px(14.);
const BODY_INSET: crate::Pixels = px(14.);
const BODY_BOTTOM: crate::Pixels = px(12.);
const BODY_GAP: crate::Pixels = px(10.);
const FOOTER_TOP: crate::Pixels = px(10.);
const ART_SIZE: crate::Pixels = px(44.);
const ART_RADIUS: crate::Pixels = px(12.);
const NEW_ICON: crate::Pixels = px(18.);
const NEW_MIN_HEIGHT: crate::Pixels = px(178.);
const LOADER_MARK: crate::Pixels = px(14.);
const LOADER_GAP: crate::Pixels = px(6.);
const COVER_HEIGHT: crate::Pixels = px(172.);
const COVER_INSET: crate::Pixels = px(12.);
const GALLERY_TOP: crate::Pixels = px(12.);
const GALLERY_BOTTOM: crate::Pixels = px(14.);
const GALLERY_GAP: crate::Pixels = px(8.);
const FAVORITE_SIZE: crate::Pixels = px(30.);
const FAVORITE_RADIUS: crate::Pixels = px(9.);
const FAVORITE_ICON: crate::Pixels = px(15.);
/// Kit draws a button's icon at this fraction of the button's custom size.
const KIT_ICON_SCALE: f32 = 0.75;

struct CardColors {
    footer: u32,
    resting_shadow: Option<u32>,
    badge: u32,
    favorite: u32,
}

const DARK: CardColors = CardColors {
    footer: 0x00000024,
    resting_shadow: None,
    badge: 0x14121E73,
    favorite: 0x14121E8C,
};

const LIGHT: CardColors = CardColors {
    footer: 0x00000006,
    resting_shadow: Some(0x0000000A),
    badge: 0xFFFFFF8C,
    favorite: 0xFFFFFFBF,
};

fn card_colors(palette: Palette) -> &'static CardColors {
    match palette {
        Palette::Dark => &DARK,
        Palette::Light => &LIGHT,
    }
}

/// Builds an instance card; a `selected` card takes the selected row's lift.
pub fn instance_card(id: impl Into<ElementId>, selected: bool, cx: &App) -> Stateful<Div> {
    let palette = Palette::current(cx);
    let rows = palette.list_colors();
    let colors = palette.colors();
    let (fill, elevation) = if selected {
        (rows.selected, rows.selected_elevation())
    } else {
        let mut lift = colors.highlight_elevation();
        lift.extend(card_colors(palette).resting_shadow.map(resting_drop));
        (rows.odd, lift)
    };
    v_flex()
        .id(id)
        .w(CARD_WIDTH)
        .flex_shrink_0()
        .overflow_hidden()
        .rounded(CARD_RADIUS)
        .bg(rgb(fill))
        .shadow(elevation)
}

fn resting_drop(color: u32) -> BoxShadow {
    BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), px(1.)),
        blur_radius: px(2.),
        spread_radius: px(0.),
        inset: false,
    }
}

/// Builds the card body that holds the art, title and metadata.
pub fn card_body() -> Div {
    v_flex()
        .w_full()
        .gap(BODY_GAP)
        .pt(BODY_TOP)
        .px(BODY_INSET)
        .pb(BODY_BOTTOM)
}

/// Builds the recessed well for a card's instance art.
pub fn card_art(cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    h_flex()
        .size(ART_SIZE)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded(ART_RADIUS)
        .bg(rgb(colors.menu_picker_well))
        .shadow(colors.list_well_elevation())
}

/// Builds the footer band whose actions align to the card's end.
pub fn card_footer(cx: &App) -> Div {
    let palette = Palette::current(cx);
    h_flex()
        .w_full()
        .justify_end()
        .gap(BODY_GAP)
        .pt(FOOTER_TOP)
        .px(BODY_INSET)
        .pb(BODY_BOTTOM)
        .bg(rgba(card_colors(palette).footer))
        .shadow(vec![BoxShadow {
            color: rgba(palette.colors().menu_separator).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
            inset: true,
        }])
}

/// Builds a gallery card's cover; the caller adds the image and the overlays.
pub fn gallery_cover(cx: &App) -> Div {
    div()
        .relative()
        .w_full()
        .h(COVER_HEIGHT)
        .flex_shrink_0()
        .overflow_hidden()
        .bg(rgb(Palette::current(cx).colors().menu_picker_well))
}

/// Builds the translucent instance badge at the cover's bottom start corner.
pub fn gallery_badge(cx: &App) -> Div {
    h_flex()
        .absolute()
        .left(COVER_INSET)
        .bottom(COVER_INSET)
        .size(ART_SIZE)
        .items_center()
        .justify_center()
        .rounded(ART_RADIUS)
        .bg(rgba(card_colors(Palette::current(cx)).badge))
}

/// Builds the translucent favorite action at the cover's top end corner.
pub fn gallery_favorite(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Button {
    let fill: crate::Hsla = rgba(card_colors(Palette::current(cx)).favorite).into();
    let style = ButtonCustomVariant::new(cx)
        .color(fill)
        .foreground(cx.theme().foreground)
        .hover(fill)
        .active(fill);
    let label = label.into();
    Button::new(id)
        .custom(style)
        .absolute()
        .top(COVER_INSET)
        .right(COVER_INSET)
        .bg(fill)
        .with_size(Size::Size(FAVORITE_ICON * KIT_ICON_SCALE.recip()))
        .size(FAVORITE_SIZE)
        .rounded(FAVORITE_RADIUS)
        .icon(IconName::Star)
        .accessibility_label(label.clone())
        .tooltip(label)
}

/// Builds a gallery card's body under the cover.
pub fn gallery_body() -> Div {
    v_flex()
        .w_full()
        .gap(GALLERY_GAP)
        .pt(GALLERY_TOP)
        .px(BODY_INSET)
        .pb(GALLERY_BOTTOM)
}

/// Builds a card's loader item: the loader mark when one is drawn, then its name.
pub fn card_loader(kind: &str, name: impl Into<SharedString>, cx: &App) -> Div {
    let mark =
        crate::LoaderMark::for_kind(kind).map(|mark| crate::loader_mark(mark, LOADER_MARK, cx));
    h_flex()
        .flex_shrink_0()
        .gap(LOADER_GAP)
        .children(mark)
        .child(
            div()
                .text_size(list::META_TEXT)
                .line_height(list::META_LINE)
                .font_weight(tokens::INPUT_WEIGHT)
                .text_color(rgb(Palette::current(cx).colors().icon_button_foreground))
                .child(name.into()),
        )
}

/// Builds the card that starts a new instance; the caller attaches the action.
pub fn new_instance_card(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let colors = Palette::current(cx).colors();
    let tone = rgb(colors.icon_button_foreground);
    let well = h_flex()
        .size(ART_SIZE)
        .items_center()
        .justify_center()
        .rounded(ART_RADIUS)
        .bg(cx.theme().secondary)
        .shadow(colors.list_well_elevation())
        .child(Icon::new(IconName::Plus).size(NEW_ICON).text_color(tone));
    v_flex()
        .id(id)
        .w(CARD_WIDTH)
        .min_h(NEW_MIN_HEIGHT)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(BODY_GAP)
        .rounded(CARD_RADIUS)
        .bg(rgb(Palette::current(cx).list_colors().even))
        .cursor_pointer()
        .child(well)
        .child(
            div()
                .text_size(list::VALUE_TEXT)
                .line_height(list::VALUE_LINE)
                .font_weight(tokens::SELECT_WEIGHT)
                .text_color(tone)
                .child(label.into()),
        )
}

#[cfg(test)]
#[path = "../../../tests/frontend/ui/src/card.rs"]
mod tests;
