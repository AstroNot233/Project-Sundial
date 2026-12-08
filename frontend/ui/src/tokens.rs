// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Component tokens from Ardot's implementation page. Colors are semantic roles;
//! the metrics are logical pixels at the design's native desktop density.

use crate::{BoxShadow, FontWeight, Pixels, point, px, rgba};

pub(crate) mod list;

pub(super) const UI_FONT_FAMILY: &str = "Noto Sans SC";

pub(super) const CONTROL_RADIUS: Pixels = px(10.);
pub(super) const CONTROL_HEIGHT: Pixels = px(36.);
pub(super) const COMPACT_BUTTON_HEIGHT: Pixels = px(34.);
pub(super) const SMALL_BUTTON_HEIGHT: Pixels = px(30.);
pub(super) const SMALL_BUTTON_RADIUS: Pixels = px(9.);
pub(super) const PLAY_BUTTON_HEIGHT: Pixels = px(56.);
pub(super) const PLAY_BUTTON_WIDTH: Pixels = px(208.);
pub(super) const PLAY_BUTTON_RADIUS: Pixels = px(14.);
pub(super) const GLASS_HEIGHT: Pixels = px(38.);
pub(super) const GLASS_RADIUS: Pixels = px(11.);
pub(super) const SELECT_HEIGHT: Pixels = px(32.);
pub(super) const SELECT_CHEVRON_SIZE: Pixels = px(14.);
pub(super) const SELECT_GAP: Pixels = px(5.);
pub(super) const SEGMENT_PADDING: Pixels = px(3.);
pub(super) const SEGMENT_ICON_SIZE: Pixels = px(15.);
pub(super) const COMPACT_INLINE_GAP: Pixels = px(6.);
pub(super) const SWITCH_WIDTH: Pixels = px(34.);
pub(super) const SWITCH_HEIGHT: Pixels = px(20.);
pub(super) const SWITCH_THUMB: Pixels = px(16.);
pub(super) const SWITCH_INSET: Pixels = px(2.);
pub(super) const SWITCH_ON_THUMB: &str = "#FFFFFF";
pub(super) const CHECKBOX_RADIUS: Pixels = px(5.);
pub(super) const TAG_RADIUS: Pixels = px(6.);
pub(super) const TAG_HEIGHT: Pixels = px(20.);
pub(super) const TAG_TEXT: Pixels = px(11.);
pub(super) const TAG_INSET: Pixels = px(7.);
pub(super) const TAG_SOURCE_WIDTH: Pixels = px(66.);
pub(super) const TAG_SOURCE_BOTTOM_INSET: Pixels = px(2.);
pub(super) const CHIP_COUNT_LINE: Pixels = px(16.);
pub(super) const TAG_COUNT_FONT_FAMILY: &str = "JetBrains Mono";
pub(super) const NAV_SIZE: Pixels = px(56.);
pub(super) const NAV_RADIUS: Pixels = px(12.);
pub(super) const EDGE_TABS_RADIUS: Pixels = px(14.);
pub(super) const NAV_ICON_SIZE: Pixels = px(20.);
pub(super) const NAV_GAP: Pixels = px(5.);
pub(super) const NAV_LABEL_LINE: Pixels = px(14.);
pub(super) const SIDEBAR_WIDTH: Pixels = px(72.);
pub(super) const SIDEBAR_INSET_X: Pixels = px(8.);
pub(super) const SIDEBAR_TOP: Pixels = px(6.);
pub(super) const SIDEBAR_BOTTOM: Pixels = px(14.);
pub(super) const SIDEBAR_GROUP_GAP: Pixels = px(4.);
pub(super) const SIDEBAR_SPACER_MIN: Pixels = px(8.);
pub(super) const TAB_HEIGHT: Pixels = px(38.);
pub(super) const TAB_BAR_HEIGHT: Pixels = px(42.);
pub(super) const CONTROL_TEXT: Pixels = px(14.);
pub(super) const CONTROL_LINE: Pixels = px(20.);
pub(super) const INPUT_WEIGHT: FontWeight = FontWeight::MEDIUM;
pub(super) const SELECT_TEXT: Pixels = px(13.);
pub(super) const SELECT_LINE: Pixels = px(18.);
pub(super) const SELECT_WEIGHT: FontWeight = FontWeight::SEMIBOLD;
pub(super) const ACTION_WEIGHT: FontWeight = FontWeight::EXTRA_BOLD;

pub(super) const DIALOG_WIDTH: Pixels = px(480.);
pub(super) const DIALOG_RADIUS: Pixels = px(20.);
pub(super) const POPUP_RADIUS: Pixels = px(12.);
pub(super) const TOAST_WIDTH: Pixels = px(360.);
pub(super) const MENU_WIDTH: Pixels = px(224.);
pub(super) const MENU_PADDING: Pixels = px(6.);
pub(super) const MENU_ITEM_HEIGHT: Pixels = px(34.);
pub(super) const MENU_ITEM_RADIUS: Pixels = px(8.);
pub(super) const MENU_ITEM_INSET: Pixels = px(10.);
pub(super) const MENU_SECTION_HEIGHT: Pixels = px(26.);
pub(super) const MENU_SECTION_TOP: Pixels = px(4.);
pub(super) const MENU_SECTION_LINE: Pixels = px(16.);
pub(super) const MENU_SEPARATOR_X: Pixels = px(8.);
pub(super) const MENU_SEPARATOR_Y: Pixels = px(6.);
pub(super) const MENU_ICON_SIZE: Pixels = px(16.);
pub(super) const MENU_CHECK_SIZE: Pixels = px(15.);
pub(super) const MENU_FILTER_WIDTH: Pixels = px(248.);
pub(super) const MENU_PICKER_WIDTH: Pixels = px(288.);
pub(super) const MENU_PICKER_ROW_HEIGHT: Pixels = px(48.);
pub(super) const MENU_PICKER_ICON_WELL: Pixels = px(32.);
pub(super) const MENU_PICKER_ICON_RADIUS: Pixels = px(9.);
pub(super) const MENU_PICKER_ICON_SIZE: Pixels = px(22.);
pub(super) const MENU_PICKER_ROW_START: Pixels = px(8.);
pub(super) const MENU_PICKER_SUBTITLE_LINE: Pixels = px(14.);
pub(super) const MENU_SEARCH_INSET: Pixels = px(2.);
pub(super) const MENU_SEARCH_GAP: Pixels = px(6.);
pub(super) const MENU_SEARCH_ICON_SIZE: Pixels = px(15.);
pub(super) const MENU_FILTER_ACTION_TEXT: Pixels = px(12.);
pub(super) const MENU_FILTER_FOOTER_HEIGHT: Pixels = px(36.);
pub(super) const MENU_FILTER_FOOTER_X: Pixels = px(4.);
pub(super) const MENU_FILTER_FOOTER_Y: Pixels = px(2.);
pub(super) const MENU_CHECKBOX_SIZE: Pixels = px(16.);
pub(super) const MENU_CHECKBOX_TICK: Pixels = px(11.);
pub(super) const PROGRESS_HEIGHT: Pixels = px(6.);
pub(super) const PROGRESS_SUCCESS: u32 = 0x6BC63E;
pub(super) const PROGRESS_ERROR: u32 = 0xF2545B;

pub(super) const BUTTON_START: Pixels = px(12.);
pub(super) const BUTTON_END: Pixels = px(14.);
pub(super) const INPUT_START: Pixels = px(12.);
pub(super) const INPUT_END: Pixels = px(8.);
pub(super) const INPUT_GAP: Pixels = px(10.);
pub(super) const SELECT_START: Pixels = px(10.);
pub(super) const SELECT_END: Pixels = px(8.);

pub(crate) fn shadow(color: u32, blur_radius: Pixels, inset: bool) -> BoxShadow {
    shadow_offset(color, px(1.), blur_radius, inset)
}

pub(crate) fn shadow_offset(
    color: u32,
    y_offset: Pixels,
    blur_radius: Pixels,
    inset: bool,
) -> BoxShadow {
    BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), y_offset),
        blur_radius,
        spread_radius: px(0.),
        inset,
    }
}
