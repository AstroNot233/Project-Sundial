// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Rows of Ardot's `ListRow` set. A row owns its tier fill, selection and
//! column geometry; the caller fills the columns and owns every interaction.

mod header;

use gpui_kit::{component::button::ButtonCustomVariant, prelude::FluentBuilder};

use crate::{
    ActiveTheme, App, Button, ButtonVariants, Div, ElementId, Icon, InteractiveElement, Palette,
    ParentElement, SharedString, Sizable, Size, Stateful, Styled, div, h_flex, rgb, rgba,
    tokens::{self, list},
    v_flex,
};

pub use header::{
    ListSort, list_group_header, list_group_toggle, list_header, list_header_cell,
    list_section_label,
};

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
    fn sized(self, kind: ListRowKind, cell: Div) -> Div {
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
            .items_start()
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
        .shadow(colors.menu_picker_well_elevation())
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

/// Builds a truncated row title; a `dimmed` title marks disabled content.
pub fn list_title(kind: ListRowKind, text: impl Into<SharedString>, dimmed: bool, cx: &App) -> Div {
    let (size, line) = match kind {
        ListRowKind::Content => (list::TITLE_TEXT, list::TITLE_LINE),
        ListRowKind::Instance => (list::TITLE_LARGE_TEXT, list::TITLE_LARGE_LINE),
        ListRowKind::Resource => (list::TITLE_LARGE_TEXT, list::RESOURCE_TITLE_LINE),
    };
    let color = if dimmed {
        cx.theme().muted_foreground
    } else {
        cx.theme().foreground
    };
    h_flex().min_w_0().gap(list::TITLE_GAP).child(
        div()
            .min_w_0()
            .truncate()
            .text_size(size)
            .line_height(line)
            .font_weight(tokens::ACTION_WEIGHT)
            .text_color(color)
            .child(text.into()),
    )
}

/// Builds a line of secondary metadata items separated by the design gap.
pub fn list_meta_line() -> Div {
    h_flex().min_w_0().gap(list::META_GROUP_GAP)
}

/// Builds the wider-spaced line of resource statistics.
pub fn list_stat_line() -> Div {
    h_flex().flex_shrink_0().gap(list::STAT_GROUP_GAP)
}

/// Builds one metadata item, optionally led by a small icon.
pub fn list_meta(icon: Option<Icon>, text: impl Into<SharedString>, cx: &App) -> Div {
    let muted = cx.theme().muted_foreground;
    h_flex()
        .min_w_0()
        .gap(list::META_GAP)
        .children(icon.map(|icon| icon.size(list::META_ICON).text_color(muted)))
        .child(meta_text(text, muted))
}

fn meta_text(text: impl Into<SharedString>, color: crate::Hsla) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(list::META_TEXT)
        .line_height(list::META_LINE)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(color)
        .child(text.into())
}

/// Builds a resource description line under the title.
pub fn list_description(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .w_full()
        .min_w_0()
        .truncate()
        .text_size(list::VALUE_TEXT)
        .line_height(list::VALUE_LINE)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Builds a download or update statistic with an emphasized value.
pub fn list_stat(
    icon: impl Into<Icon>,
    value: impl Into<SharedString>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let colors = Palette::current(cx).colors();
    let muted = cx.theme().muted_foreground;
    h_flex()
        .flex_shrink_0()
        .gap(list::META_GAP)
        .child(icon.into().size(list::VALUE_TEXT).text_color(muted))
        .child(
            meta_text(value, rgb(colors.icon_button_foreground).into())
                .font_weight(tokens::ACTION_WEIGHT),
        )
        .child(meta_text(label, muted))
}

/// Builds the version column: an emphasized value above its file name.
pub fn list_version(
    value: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    dimmed: bool,
    cx: &App,
) -> Div {
    let value_color = if dimmed {
        cx.theme().muted_foreground
    } else {
        cx.theme().foreground
    };
    ListColumn::Version.sized(
        ListRowKind::Content,
        v_flex()
            .gap(list::CONTENT_TITLE_GAP)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(list::VALUE_TEXT)
                    .line_height(list::VALUE_LINE)
                    .font_weight(tokens::SELECT_WEIGHT)
                    .text_color(value_color)
                    .child(value.into()),
            )
            .child(meta_text(detail, cx.theme().muted_foreground)),
    )
}

/// Builds the loader column with its mark and name.
pub fn list_loader(icon: impl Into<Icon>, name: impl Into<SharedString>, cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    ListColumn::Loader.sized(
        ListRowKind::Instance,
        h_flex()
            .gap(list::LABEL_GAP)
            .child(
                icon.into()
                    .size(list::LABEL_ICON)
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(list::VALUE_TEXT)
                    .line_height(list::VALUE_LINE)
                    .font_weight(tokens::INPUT_WEIGHT)
                    .text_color(rgb(colors.icon_button_foreground))
                    .child(name.into()),
            ),
    )
}

/// Builds the monospaced game version column; callers may append a kind tag.
pub fn list_game_version(version: impl Into<SharedString>, cx: &App) -> Div {
    ListColumn::GameVersion.sized(
        ListRowKind::Instance,
        h_flex().gap_2().child(
            div()
                .min_w_0()
                .truncate()
                .font_family(tokens::TAG_COUNT_FONT_FAMILY)
                .text_size(list::VALUE_TEXT)
                .line_height(list::VALUE_LINE)
                .font_weight(tokens::INPUT_WEIGHT)
                .text_color(cx.theme().foreground)
                .child(version.into()),
        ),
    )
}

/// Builds the small inline badge that marks a disabled or dependency entry.
pub fn list_badge(label: impl Into<SharedString>, cx: &App) -> Div {
    let colors = Palette::current(cx).colors();
    h_flex()
        .flex_shrink_0()
        .h(list::BADGE_HEIGHT)
        .px(list::BADGE_INSET)
        .rounded(tokens::TAG_RADIUS)
        .bg(rgb(colors.tag))
        .shadow(colors.tag_elevation())
        .text_size(list::BADGE_TEXT)
        .line_height(list::BADGE_HEIGHT)
        .font_weight(tokens::INPUT_WEIGHT)
        .text_color(cx.theme().muted_foreground)
        .child(label.into())
}

/// Builds the trailing action column, aligned to the row's end.
pub fn list_actions(kind: ListRowKind) -> Div {
    let gap = match kind {
        ListRowKind::Instance => list::INSTANCE_ACTION_GAP,
        ListRowKind::Content | ListRowKind::Resource => list::ACTION_GAP,
    };
    ListColumn::Actions.sized(kind, h_flex().justify_end().gap(gap))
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
        .foreground(cx.theme().muted_foreground)
        .hover(hover)
        .active(hover);
    let label = label.into();
    Button::new(id)
        .custom(style)
        .with_size(Size::Size(glyph))
        .size(side)
        .rounded(list::ACTION_RADIUS)
        .icon(icon.into())
        .accessibility_label(label.clone())
        .tooltip(label)
}

/// Colors an icon with the update-available accent used in content rows.
pub fn list_update_icon(icon: impl Into<Icon>, cx: &App) -> Icon {
    icon.into()
        .size(list::ACTION_ICON)
        .text_color(rgb(Palette::current(cx).list_colors().update))
}

#[cfg(test)]
#[path = "../../../tests/frontend/ui/src/list.rs"]
mod tests;
