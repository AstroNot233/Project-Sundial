// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! List row, group header and column header tokens from Ardot's `ListRow` set.

use crate::{BoxShadow, FontWeight, Pixels, px};

pub(crate) const INSTANCE_HEIGHT: Pixels = px(72.);
pub(crate) const CONTENT_HEIGHT: Pixels = px(60.);
pub(crate) const RESOURCE_MIN_HEIGHT: Pixels = px(106.);
pub(crate) const GROUP_HEIGHT: Pixels = px(48.);
pub(crate) const GROUP_TOP: Pixels = px(8.);
pub(crate) const GROUP_START: Pixels = px(22.);
pub(crate) const GROUP_END: Pixels = px(28.);
pub(crate) const GROUP_GAP: Pixels = px(10.);
pub(crate) const GROUP_CHEVRON: Pixels = px(14.);
pub(crate) const GROUP_ACTION: Pixels = px(28.);
pub(crate) const SECTION_HEIGHT: Pixels = px(42.);
pub(crate) const SECTION_TOP: Pixels = px(16.);
pub(crate) const SECTION_BOTTOM: Pixels = px(10.);
pub(crate) const SECTION_GAP: Pixels = px(12.);
pub(crate) const SECTION_START: Pixels = px(24.);
pub(crate) const HEADER_HEIGHT: Pixels = px(36.);
pub(crate) const HEADER_TEXT: Pixels = px(11.);
pub(crate) const HEADER_LINE: Pixels = px(14.);
pub(crate) const HEADER_WEIGHT: FontWeight = FontWeight::BOLD;
pub(crate) const HEADER_SORT_ICON: Pixels = px(12.);

pub(crate) const INSTANCE_INSET: Pixels = px(28.);
pub(crate) const INSTANCE_GAP: Pixels = px(16.);
pub(crate) const CONTENT_START: Pixels = px(20.);
pub(crate) const CONTENT_END: Pixels = px(24.);
pub(crate) const CONTENT_GAP: Pixels = px(14.);
pub(crate) const RESOURCE_INSET_Y: Pixels = px(12.);

pub(crate) const ART_INSTANCE: Pixels = px(44.);
pub(crate) const ART_CONTENT: Pixels = px(40.);
pub(crate) const ART_RESOURCE: Pixels = px(52.);
pub(crate) const ART_RADIUS: Pixels = px(10.);
pub(crate) const ART_LARGE_RADIUS: Pixels = px(12.);

pub(crate) const TITLE_TEXT: Pixels = px(14.);
pub(crate) const TITLE_LINE: Pixels = px(20.);
pub(crate) const TITLE_LARGE_TEXT: Pixels = px(15.);
pub(crate) const TITLE_LARGE_LINE: Pixels = px(21.);
pub(crate) const RESOURCE_TITLE_LINE: Pixels = px(22.);
pub(crate) const TITLE_GAP: Pixels = px(6.);
pub(crate) const RESOURCE_TAG_GAP: Pixels = px(8.);
pub(crate) const CONTENT_TITLE_GAP: Pixels = px(2.);
pub(crate) const META_TEXT: Pixels = px(12.);
pub(crate) const META_LINE: Pixels = px(16.);
pub(crate) const META_ICON: Pixels = px(12.);
pub(crate) const META_GAP: Pixels = px(5.);
pub(crate) const META_GROUP_GAP: Pixels = px(10.);
pub(crate) const STAT_GROUP_GAP: Pixels = px(16.);
pub(crate) const VALUE_TEXT: Pixels = px(13.);
pub(crate) const VALUE_LINE: Pixels = px(18.);
pub(crate) const LABEL_ICON: Pixels = px(14.);
pub(crate) const LABEL_GAP: Pixels = px(7.);
pub(crate) const BADGE_HEIGHT: Pixels = px(18.);
pub(crate) const BADGE_TEXT: Pixels = px(10.);
pub(crate) const BADGE_INSET: Pixels = px(6.);

pub(crate) const VERSION_COLUMN: Pixels = px(250.);
pub(crate) const CONTENT_ACTIONS: Pixels = px(180.);
pub(crate) const LOADER_COLUMN: Pixels = px(120.);
pub(crate) const GAME_VERSION_COLUMN: Pixels = px(196.);
pub(crate) const INSTANCE_ACTIONS: Pixels = px(192.);
pub(crate) const ACTION_GAP: Pixels = px(4.);
pub(crate) const INSTANCE_ACTION_GAP: Pixels = px(2.);
pub(crate) const ACTION_SIZE: Pixels = px(30.);
pub(crate) const ACTION_ICON: Pixels = px(15.);
pub(crate) const INSTANCE_ACTION_SIZE: Pixels = px(34.);
pub(crate) const INSTANCE_ACTION_ICON: Pixels = px(16.);
pub(crate) const ACTION_RADIUS: Pixels = px(9.);

pub(crate) struct ListColors {
    pub(crate) odd: u32,
    pub(crate) even: u32,
    pub(crate) selected: u32,
    pub(crate) rule: u32,
    pub(crate) section_rule: u32,
    pub(crate) update: u32,
    selected_highlight: u32,
    selected_shadow: Option<u32>,
}

pub(crate) const DARK: ListColors = ListColors {
    odd: 0x2A2C3C,
    even: 0x252635,
    selected: 0x373B55,
    rule: 0xFFFFFF14,
    section_rule: 0xFFFFFF0F,
    // The mockup's #6BB36B falls below 4.5:1 on the selected row.
    update: 0x76BE76,
    selected_highlight: 0xFFFFFF17,
    selected_shadow: None,
};

pub(crate) const LIGHT: ListColors = ListColors {
    odd: 0xEFF1F4,
    even: 0xE8EBEF,
    selected: 0xFFFFFF,
    rule: 0x00000014,
    section_rule: 0x00000012,
    // A darker green keeps the update glyph at 4.5:1 on every light row.
    update: 0x2B7330,
    selected_highlight: 0xFFFFFFE6,
    selected_shadow: Some(0x0000001A),
};

impl ListColors {
    pub(crate) fn selected_elevation(&self) -> Vec<BoxShadow> {
        self.selected_shadow
            .into_iter()
            .map(|color| super::shadow(color, px(3.), false))
            .chain([super::shadow(self.selected_highlight, px(0.), true)])
            .collect()
    }
}
