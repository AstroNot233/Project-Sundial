// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Rows of Ardot's `ListRow` set. A row owns its tier fill, selection and
//! column geometry; the caller fills the columns and owns every interaction.

use gpui_kit::{
    base::LogicalStyledExt, component::button::ButtonCustomVariant, prelude::FluentBuilder,
};

use crate::{
    ActiveTheme, App, Button, ButtonVariants, Div, ElementId, Icon, IconName, InteractiveElement,
    Palette, ParentElement, SharedString, Sizable, Size, Stateful, Styled, TagKind, div, h_flex,
    rgb, rgba, tag,
    tokens::{self, list},
    v_flex,
};

/// A column shared by a row kind and its column header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListColumn {
    /// The leading selection checkbox.
    Select,
    /// The icon well.
    Art,
    /// The title and metadata column that takes the remaining width.
    Primary,
    /// The installed version and file name.
    Version,
    /// The mod loader label.
    Loader,
    /// The Minecraft version in a monospaced face.
    GameVersion,
    /// The trailing actions.
    Actions,
}

impl ListColumn {
    pub(super) fn sized(self, kind: ListRowKind, cell: Div) -> Div {
        match self {
            Self::Select => cell.w(tokens::SWITCH_THUMB).flex_shrink_0(),
            Self::Art => cell.w(art_size(kind)).flex_shrink_0(),
            Self::Primary => cell.flex_1().min_w_0(),
            Self::Version => cell.w(list::VERSION_COLUMN).flex_shrink_1().min_w_0(),
            Self::Loader => cell.w(list::LOADER_COLUMN).flex_shrink_1().min_w_0(),
            Self::GameVersion => cell.w(list::GAME_VERSION_COLUMN).flex_shrink_1().min_w_0(),
            Self::Actions => match kind {
                ListRowKind::Instance => cell.w(list::INSTANCE_ACTIONS).flex_shrink_0(),
                ListRowKind::Content => cell.w(list::CONTENT_ACTIONS).flex_shrink_0(),
                ListRowKind::Resource => cell.flex_shrink_0(),
            },
        }
    }
}

/// Density and column layout of a list row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListRowKind {
    /// A 72px instance library row with loader, version and launch columns.
    Instance,
    /// A 60px installed-content row with a version column and inline actions.
    Content,
    /// A catalog result whose height follows its description and tags.
    Resource,
}

impl ListRowKind {
    /// The fixed row height, or `None` when the row grows with its content.
    pub fn height(self) -> Option<crate::Pixels> {
        match self {
            Self::Instance => Some(list::INSTANCE_HEIGHT),
            Self::Content => Some(list::CONTENT_HEIGHT),
            Self::Resource => None,
        }
    }
}

/// Kit draws a button's icon at this fraction of the button's custom size.
const KIT_ICON_SCALE: f32 = 0.75;

/// Builds a row whose fill alternates by `index` and lifts when `selected`.
pub fn list_row(
    id: impl Into<ElementId>,
    kind: ListRowKind,
    index: usize,
    selected: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = Palette::current(cx).list_colors();
    let row = h_flex()
        .id(id)
        .w_full()
        .flex_shrink_0()
        .bg(rgb(row_fill(colors, index, selected)));
    let row = match kind {
        ListRowKind::Instance => row
            .h(list::INSTANCE_HEIGHT)
            .px(list::INSTANCE_INSET)
            .gap(list::INSTANCE_GAP),
        ListRowKind::Content => row
            .h(list::CONTENT_HEIGHT)
            .pl(list::CONTENT_START)
            .pr(list::CONTENT_END)
            .gap(list::CONTENT_GAP),
        ListRowKind::Resource => row
            .min_h(list::RESOURCE_MIN_HEIGHT)
            .px(list::CONTENT_START)
            .py(list::RESOURCE_INSET_Y)
            .gap(list::CONTENT_GAP),
    };
    row.when(selected, |row| row.shadow(colors.selected_elevation()))
}

/// Picks the tier fill: even indexes take the first tier, and selection overrides both.
fn row_fill(colors: &list::ListColors, index: usize, selected: bool) -> u32 {
    if selected {
        colors.selected
    } else if index.is_multiple_of(2) {
        colors.odd
    } else {
        colors.even
    }
}

/// Builds an empty column cell sized for `column` in a row of `kind`.
pub fn list_cell(kind: ListRowKind, column: ListColumn) -> Div {
    column.sized(kind, h_flex().items_center())
}

/// Builds the recessed square that frames a row's icon or artwork.
pub fn list_art(kind: ListRowKind, cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    let radius = match kind {
        ListRowKind::Resource => list::ART_LARGE_RADIUS,
        ListRowKind::Instance | ListRowKind::Content => list::ART_RADIUS,
    };
    h_flex()
        .size(art_size(kind))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded(radius)
        .bg(rgb(colors.menu_picker_well))
        .shadow(colors.list_well_elevation())
}

fn art_size(kind: ListRowKind) -> crate::Pixels {
    match kind {
        ListRowKind::Instance => list::ART_INSTANCE,
        ListRowKind::Content => list::ART_CONTENT,
        ListRowKind::Resource => list::ART_RESOURCE,
    }
}

/// Builds the primary column: a title line followed by the caller's metadata lines.
pub fn list_primary(kind: ListRowKind, title: Div) -> Div {
    let gap = match kind {
        ListRowKind::Content => list::CONTENT_TITLE_GAP,
        ListRowKind::Instance | ListRowKind::Resource => list::TITLE_GAP,
    };
    ListColumn::Primary.sized(kind, v_flex().gap(gap).child(title))
}

/// Builds the trailing action column, aligned to the row's end.
pub fn list_actions(kind: ListRowKind) -> Div {
    let gap = match kind {
        ListRowKind::Instance => list::INSTANCE_ACTION_GAP,
        ListRowKind::Content | ListRowKind::Resource => list::ACTION_GAP,
    };
    ListColumn::Actions.sized(kind, h_flex().gap(gap))
}

/// Builds a quiet icon action for a row; `label` names it for tooltips and assistive technology.
pub fn list_icon_button(
    id: impl Into<ElementId>,
    kind: ListRowKind,
    icon: impl Into<Icon>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Button {
    let colors = Palette::current(cx).colors();
    let hover = rgba(colors.icon_button_hover).into();
    let (side, glyph) = match kind {
        ListRowKind::Instance => (list::INSTANCE_ACTION_SIZE, list::INSTANCE_ACTION_ICON),
        ListRowKind::Content | ListRowKind::Resource => (list::ACTION_SIZE, list::ACTION_ICON),
    };
    let style = ButtonCustomVariant::new(cx)
        .foreground(rgb(colors.icon_button_foreground).into())
        .hover(hover)
        .active(hover);
    let label = label.into();
    Button::new(id)
        .custom(style)
        .with_size(Size::Size(glyph * KIT_ICON_SCALE.recip()))
        .size(side)
        .rounded(list::ACTION_RADIUS)
        .icon(icon.into())
        .accessibility_label(label.clone())
        .tooltip(label)
}

/// Keeps an empty action slot so the controls after it stay in their column.
pub fn list_action_spacer() -> Div {
    div().size(list::ACTION_SIZE).flex_shrink_0()
}

/// Centers a non-interactive status glyph in the content row's action slot.
pub fn list_slot_icon(icon: impl Into<Icon>, cx: &App) -> Div {
    list_action_spacer()
        .flex()
        .items_center()
        .justify_center()
        .child(
            icon.into()
                .size(list::LABEL_ICON)
                .text_color(cx.theme().muted_foreground),
        )
}

/// Builds the update-available glyph in a row action slot.
pub fn list_update_icon(icon: impl Into<Icon>, cx: &App) -> Div {
    h_flex()
        .size(list::ACTION_SIZE)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .child(
            icon.into()
                .size(list::ACTION_ICON)
                .text_color(rgb(Palette::current(cx).list_colors().update)),
        )
}

/// Direction of the active sort column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListSort {
    Ascending,
    Descending,
}

/// Builds the band above a group of rows; the caller appends trailing actions.
pub fn list_group_header(id: impl Into<ElementId>, toggle: Button, cx: &App) -> Stateful<Div> {
    h_flex()
        .id(id)
        .w_full()
        .flex_shrink_0()
        .h(list::GROUP_HEIGHT)
        .pt(list::GROUP_TOP)
        .pl(list::GROUP_START - list::ACTION_GAP)
        .pr(list::GROUP_END)
        .justify_between()
        .bg(cx.theme().background)
        .child(toggle)
}

/// Builds the disclosure button with a group's name and member count.
pub fn list_group_toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    count: usize,
    expanded: bool,
    cx: &App,
) -> Button {
    let colors = Palette::current(cx).colors();
    let hover = rgba(colors.icon_button_hover).into();
    let label = label.into();
    let id = id.into();
    let chevron = if expanded {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    };
    let style = ButtonCustomVariant::new(cx)
        .foreground(cx.theme().foreground)
        .hover(hover)
        .active(hover);
    Button::new(id.clone())
        .custom(style)
        .h(list::GROUP_ACTION)
        .ps(list::ACTION_GAP, cx)
        .pe(list::ACTION_GAP, cx)
        .rounded(list::ACTION_RADIUS)
        .toggled(expanded)
        .accessibility_label(SharedString::from(format!("{label}, {count}")))
        .child(
            h_flex()
                .gap(list::GROUP_GAP)
                .child(
                    Icon::new(chevron)
                        .size(list::GROUP_CHEVRON)
                        .text_color(rgb(colors.icon_button_foreground)),
                )
                .child(
                    div()
                        .text_size(list::TITLE_TEXT)
                        .line_height(list::TITLE_LINE)
                        .font_weight(tokens::ACTION_WEIGHT)
                        .child(label),
                )
                .child(tag((id, "count"), TagKind::Count, count.to_string(), cx)),
        )
}

/// Builds the caption and rule that introduce rows outside every group.
pub fn list_section_label(label: impl Into<SharedString>, cx: &App) -> Div {
    let colors = Palette::current(cx).list_colors();
    h_flex()
        .w_full()
        .flex_shrink_0()
        .h(list::SECTION_HEIGHT)
        .pt(list::SECTION_TOP)
        .pb(list::SECTION_BOTTOM)
        .pl(list::SECTION_START)
        .pr(list::GROUP_END)
        .gap(list::SECTION_GAP)
        .child(
            div()
                .flex_shrink_0()
                .text_size(list::META_TEXT)
                .line_height(list::META_LINE)
                .font_weight(tokens::SELECT_WEIGHT)
                .text_color(cx.theme().muted_foreground)
                .child(label.into()),
        )
        .child(div().flex_1().h_px().bg(rgba(colors.section_rule)))
}

/// Builds a column header row whose columns line up with rows of `kind`.
pub fn list_header(kind: ListRowKind, cx: &App) -> Div {
    let colors = Palette::current(cx).list_colors();
    let header = h_flex()
        .w_full()
        .flex_shrink_0()
        .h(list::HEADER_HEIGHT)
        .border_b_1()
        .border_color(rgba(colors.rule))
        .bg(cx.theme().background);
    match kind {
        ListRowKind::Instance => header.px(list::INSTANCE_INSET).gap(list::INSTANCE_GAP),
        ListRowKind::Content | ListRowKind::Resource => header
            .pl(list::CONTENT_START)
            .pr(list::CONTENT_END)
            .gap(list::CONTENT_GAP),
    }
}

/// Builds a column caption; the active sort column carries the accent and an arrow.
pub fn list_header_cell(
    kind: ListRowKind,
    column: ListColumn,
    label: impl Into<SharedString>,
    sort: Option<ListSort>,
    cx: &App,
) -> Div {
    let colors = Palette::current(cx).colors();
    let color = if sort.is_some() {
        rgb(colors.accent_text).into()
    } else {
        cx.theme().muted_foreground
    };
    column.sized(
        kind,
        h_flex()
            .gap(list::ACTION_GAP)
            .text_size(list::HEADER_TEXT)
            .line_height(list::HEADER_LINE)
            .font_weight(list::HEADER_WEIGHT)
            .text_color(color)
            .child(div().min_w_0().truncate().child(label.into()))
            .children(sort.map(|sort| {
                Icon::new(match sort {
                    ListSort::Ascending => IconName::ArrowUp,
                    ListSort::Descending => IconName::ArrowDown,
                })
                .size(list::HEADER_SORT_ICON)
                .text_color(color)
            })),
    )
}

#[cfg(test)]
#[path = "../../../tests/frontend/ui/src/list.rs"]
mod tests;
