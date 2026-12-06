// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Component tokens from Ardot's implementation page. Colors are semantic roles;
//! the metrics are logical pixels at the design's native desktop density.

use crate::{BoxShadow, FontWeight, Hsla, Pixels, point, px, rgb, rgba};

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
pub(super) const SEGMENT_PADDING: Pixels = px(3.);
pub(super) const SEGMENT_ICON_SIZE: Pixels = px(15.);
pub(super) const COMPACT_INLINE_GAP: Pixels = px(6.);
pub(super) const SEGMENT_LABEL_LIFT: Pixels = px(1.);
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
pub(super) const MENU_PICKER_ICON_SIZE: Pixels = px(18.);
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

pub(super) struct Colors {
    pub(super) foreground: &'static str,
    pub(super) muted_text: &'static str,
    pub(super) primary: &'static str,
    pub(super) on_primary: &'static str,
    pub(super) secondary: &'static str,
    pub(super) secondary_hover: &'static str,
    pub(super) focus: &'static str,
    pub(super) selected_tab: &'static str,
    pub(super) toolbar: u32,
    pub(super) icon_button_foreground: u32,
    pub(super) accent_soft: u32,
    pub(super) accent_text: u32,
    pub(super) nav_selected: u32,
    pub(super) glass: u32,
    pub(super) tag: u32,
    pub(super) amber: u32,
    pub(super) amber_fill: u32,
    pub(super) teal: u32,
    pub(super) teal_fill: u32,
    pub(super) icon_button_hover: u32,
    pub(super) switch_track: &'static str,
    pub(super) switch_off_thumb: u32,
    pub(super) surface: u32,
    pub(super) menu: &'static str,
    pub(super) menu_highlight: &'static str,
    pub(super) menu_bg: u32,
    pub(super) menu_selected_bg: u32,
    pub(super) menu_hover: u32,
    pub(super) menu_separator: u32,
    pub(super) menu_section: u32,
    pub(super) menu_danger: u32,
    pub(super) menu_accent: u32,
    pub(super) menu_search_bg: u32,
    pub(super) menu_checkbox_tick: u32,
    pub(super) menu_picker_well: u32,
    pub(super) menu_inner_highlight: Option<u32>,
    pub(super) menu_shadow_far: u32,
    pub(super) menu_shadow_near: u32,
    menu_picker_well_inner: u32,
    chip_highlight: u32,
    chip_shadow: u32,
    menu_picker_well_inner_blur: Pixels,
    menu_picker_well_drop: Option<u32>,
    pub(super) progress_track: u32,
    chrome: &'static str,
    field: &'static str,
    recessed: u32,
    primary_highlight: u32,
    primary_shadow: u32,
    secondary_highlight: u32,
    secondary_shadow: Option<u32>,
    tag_highlight: u32,
    input_shadow: u32,
    glass_highlight: u32,
    glass_shadow: u32,
    glass_blur: Pixels,
}

pub(super) const DARK: Colors = Colors {
    foreground: "#EBECF4",
    muted_text: "#A4A7BB",
    primary: "#F066A4",
    on_primary: "#1E1418",
    secondary: "#3F4259",
    secondary_hover: "#484C66",
    focus: "#F066A4",
    selected_tab: "#1F212E",
    toolbar: 0x323549,
    icon_button_foreground: 0xB0B2C4,
    accent_soft: 0x4A2C3D,
    // The brand pink needs a lighter tone over the soft accent surface.
    accent_text: 0xF477AF,
    nav_selected: 0x44303F,
    glass: 0x323549D1,
    tag: 0x343649,
    amber: 0xDDB055,
    amber_fill: 0xDDB05524,
    teal: 0x57BDB7,
    teal_fill: 0x57BDB724,
    icon_button_hover: 0xFFFFFF18,
    switch_track: "#45485E",
    switch_off_thumb: 0xA4A7BB,
    surface: 0x2D3138,
    menu: "#35384D",
    menu_highlight: "#5B3450",
    menu_bg: 0x35384D,
    menu_selected_bg: 0x5B3450,
    menu_hover: 0xFFFFFF0F,
    menu_separator: 0xFFFFFF0F,
    menu_section: 0x808399,
    menu_danger: 0xE5767A,
    menu_accent: 0xF066A4,
    menu_search_bg: 0x1A1B26,
    menu_checkbox_tick: 0x1E1418,
    menu_picker_well: 0x1D1F2B,
    menu_inner_highlight: Some(0xFFFFFF0F),
    menu_shadow_far: 0x0000006B,
    menu_shadow_near: 0x00000047,
    menu_picker_well_inner: 0x00000061,
    chip_highlight: 0xFFFFFF1A,
    chip_shadow: 0x0000004D,
    menu_picker_well_inner_blur: px(1.),
    menu_picker_well_drop: Some(0xFFFFFF0D),
    progress_track: 0x4C515B,
    chrome: "#181923",
    field: "#1A1B26",
    recessed: 0x1A1B26,
    primary_highlight: 0xFFFFFF47,
    primary_shadow: 0x00000059,
    secondary_highlight: 0xFFFFFF0F,
    secondary_shadow: None,
    tag_highlight: 0xFFFFFF12,
    input_shadow: 0x00000047,
    glass_highlight: 0xFFFFFF12,
    glass_shadow: 0x00000059,
    glass_blur: px(24.),
};

pub(super) const LIGHT: Colors = Colors {
    foreground: "#1D2025",
    muted_text: "#5D626C",
    primary: "#D6538C",
    // White lettering in the mockup falls below 4.5:1 on this pink.
    on_primary: "#1E1418",
    secondary: "#FFFFFF",
    secondary_hover: "#FFFFFF",
    focus: "#A12F65",
    selected_tab: "#E3E6EA",
    toolbar: 0xF7F8FA,
    icon_button_foreground: 0x555A63,
    accent_soft: 0xF5DEE8,
    accent_text: 0x9B2E60,
    nav_selected: 0xEEDDE5,
    glass: 0xFFFFFFD6,
    tag: 0xE6E9ED,
    amber: 0x75500F,
    amber_fill: 0xA874141F,
    teal: 0x146963,
    teal_fill: 0x198E871F,
    icon_button_hover: 0x00000012,
    switch_track: "#CDD1D8",
    switch_off_thumb: 0x686D77,
    surface: 0xFFFFFF,
    menu: "#FFFFFF",
    menu_highlight: "#F7D9E6",
    menu_bg: 0xFFFFFF,
    menu_selected_bg: 0xF7D9E6,
    menu_hover: 0x0000000B,
    menu_separator: 0x00000012,
    menu_section: 0x878C95,
    menu_danger: 0xC94B55,
    menu_accent: 0xD6538C,
    menu_search_bg: 0xDCE0E6,
    menu_checkbox_tick: 0xFFFFFF,
    menu_picker_well: 0xE1E4E9,
    menu_inner_highlight: None,
    menu_shadow_far: 0x1E233229,
    menu_shadow_near: 0x1E233214,
    menu_picker_well_inner: 0xFFFFFFB3,
    chip_highlight: 0xFFFFFFE6,
    chip_shadow: 0xD6538C38,
    menu_picker_well_inner_blur: px(0.),
    menu_picker_well_drop: None,
    progress_track: 0xD4D6DA,
    chrome: "#DCDFE4",
    field: "#E2E5E9",
    recessed: 0xDCE0E6,
    primary_highlight: 0xFFFFFF59,
    primary_shadow: 0x96285A40,
    secondary_highlight: 0xFFFFFFB3,
    secondary_shadow: Some(0x00000017),
    tag_highlight: 0xFFFFFFD9,
    input_shadow: 0x00000014,
    glass_highlight: 0xFFFFFFE6,
    glass_shadow: 0x1E233224,
    glass_blur: px(20.),
};

impl Colors {
    pub(super) fn chrome(&self) -> &'static str {
        self.chrome
    }

    pub(super) fn field(&self) -> &'static str {
        self.field
    }

    pub(super) fn recessed(&self) -> Hsla {
        rgb(self.recessed).into()
    }

    pub(super) fn primary_elevation(&self) -> Vec<BoxShadow> {
        vec![
            shadow(self.primary_shadow, px(2.), false),
            shadow(self.primary_highlight, px(0.), true),
        ]
    }

    pub(super) fn secondary_elevation(&self) -> Vec<BoxShadow> {
        self.secondary_shadow
            .into_iter()
            .map(|color| shadow(color, px(2.), false))
            .chain([shadow(self.secondary_highlight, px(0.), true)])
            .collect()
    }

    /// The lift of a selected filter chip.
    pub(super) fn selected_chip_elevation(&self) -> Vec<BoxShadow> {
        vec![
            shadow(self.chip_shadow, px(2.), false),
            shadow(self.chip_highlight, px(0.), true),
        ]
    }

    /// The top highlight alone, for raised bands and selected tiles without a drop shadow.
    pub(super) fn highlight_elevation(&self) -> Vec<BoxShadow> {
        vec![shadow(self.secondary_highlight, px(0.), true)]
    }

    pub(super) fn recessed_elevation(&self) -> Vec<BoxShadow> {
        vec![shadow(self.input_shadow, px(2.), true)]
    }

    pub(super) fn tag_elevation(&self) -> Vec<BoxShadow> {
        vec![shadow(self.tag_highlight, px(0.), true)]
    }

    pub(super) fn glass_elevation(&self) -> Vec<BoxShadow> {
        vec![
            shadow(self.glass_shadow, self.glass_blur, false),
            shadow(self.glass_highlight, px(0.), true),
        ]
    }

    pub(super) fn menu_elevation(&self) -> Vec<BoxShadow> {
        self.menu_inner_highlight
            .into_iter()
            .map(|color| shadow(color, px(0.), true))
            .chain([
                // CSS/Figma blur radii are 2x GPUI's Gaussian sigma.
                shadow_offset(self.menu_shadow_far, px(12.), px(16.), false),
                shadow_offset(self.menu_shadow_near, px(2.), px(3.), false),
            ])
            .collect()
    }

    pub(super) fn menu_recessed_elevation(&self) -> Vec<BoxShadow> {
        vec![shadow(self.input_shadow, px(1.), true)]
    }

    /// The picker well's recess at the list rows' unhalved blur radius.
    pub(super) fn list_well_elevation(&self) -> Vec<BoxShadow> {
        std::iter::once(shadow(
            self.menu_picker_well_inner,
            self.menu_picker_well_inner_blur * 2.,
            true,
        ))
        .chain(
            self.menu_picker_well_drop
                .map(|color| shadow(color, px(0.), false)),
        )
        .collect()
    }

    pub(super) fn menu_picker_well_elevation(&self) -> Vec<BoxShadow> {
        std::iter::once(shadow(
            self.menu_picker_well_inner,
            self.menu_picker_well_inner_blur,
            true,
        ))
        .chain(
            self.menu_picker_well_drop
                .map(|color| shadow(color, px(0.), false)),
        )
        .collect()
    }
}

fn shadow(color: u32, blur_radius: Pixels, inset: bool) -> BoxShadow {
    shadow_offset(color, px(1.), blur_radius, inset)
}

fn shadow_offset(color: u32, y_offset: Pixels, blur_radius: Pixels, inset: bool) -> BoxShadow {
    BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), y_offset),
        blur_radius,
        spread_radius: px(0.),
        inset,
    }
}
