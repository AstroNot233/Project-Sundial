// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Folder tabs and the segmented selector.

use gpui_kit::{base::LogicalStyledExt, prelude::FluentBuilder};

use crate::{
    App, ElementId, Icon, Palette, ParentElement, SharedString, Sizable, Styled, Tab, TabBar, rgb,
    tokens,
};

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
