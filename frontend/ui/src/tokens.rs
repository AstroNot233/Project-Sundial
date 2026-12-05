// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Component tokens from Ardot's implementation page. Colors are semantic roles;
//! the metrics are logical pixels at the design's native desktop density.

use crate::{BoxShadow, FontWeight, Hsla, Pixels, point, px, rgb, rgba};

pub(super) const UI_FONT_FAMILY: &str = "Noto Sans SC";

pub(super) const CONTROL_RADIUS: Pixels = px(10.);
pub(super) const CONTROL_HEIGHT: Pixels = px(36.);
pub(super) const COMPACT_BUTTON_HEIGHT: Pixels = px(34.);
pub(super) const SELECT_HEIGHT: Pixels = px(32.);
pub(super) const TAB_HEIGHT: Pixels = px(38.);
pub(super) const TAB_BAR_HEIGHT: Pixels = px(42.);
pub(super) const CONTROL_TEXT: Pixels = px(14.);
pub(super) const CONTROL_LINE: Pixels = px(20.);
pub(super) const INPUT_WEIGHT: FontWeight = FontWeight::MEDIUM;
pub(super) const SELECT_TEXT: Pixels = px(13.);
pub(super) const SELECT_LINE: Pixels = px(18.);
pub(super) const SELECT_WEIGHT: FontWeight = FontWeight::SEMIBOLD;
pub(super) const ACTION_WEIGHT: FontWeight = FontWeight::EXTRA_BOLD;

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
    pub(super) focus: &'static str,
    pub(super) selected_tab: &'static str,
    pub(super) icon_button_foreground: u32,
    pub(super) icon_button_selected: u32,
    pub(super) icon_button_hover: u32,
    pub(super) switch_track: &'static str,
    recessed: u32,
    primary_highlight: u32,
    primary_shadow: u32,
    secondary_highlight: u32,
    secondary_shadow: Option<u32>,
    input_shadow: u32,
}

pub(super) const DARK: Colors = Colors {
    foreground: "#EBECF4",
    muted_text: "#A4A7BB",
    primary: "#F066A4",
    on_primary: "#1E1418",
    secondary: "#3F4259",
    focus: "#F066A4",
    selected_tab: "#1F212E",
    icon_button_foreground: 0xB0B2C4,
    icon_button_selected: 0x4A2C3D,
    icon_button_hover: 0xFFFFFF18,
    switch_track: "#81849A",
    recessed: 0x1A1B26,
    primary_highlight: 0xFFFFFF47,
    primary_shadow: 0x00000059,
    secondary_highlight: 0xFFFFFF0F,
    secondary_shadow: None,
    input_shadow: 0x00000047,
};

pub(super) const LIGHT: Colors = Colors {
    foreground: "#1D2025",
    muted_text: "#5D626C",
    primary: "#D6538C",
    // White lettering in the mockup falls below 4.5:1 on this pink.
    on_primary: "#1E1418",
    secondary: "#FFFFFF",
    focus: "#A12F65",
    selected_tab: "#E3E6EA",
    icon_button_foreground: 0x555A63,
    icon_button_selected: 0xF5DEE8,
    icon_button_hover: 0x00000012,
    switch_track: "#777B85",
    recessed: 0xE2E5E9,
    primary_highlight: 0xFFFFFF59,
    primary_shadow: 0x96285A40,
    secondary_highlight: 0xFFFFFFB3,
    secondary_shadow: Some(0x00000017),
    input_shadow: 0x00000014,
};

impl Colors {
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

    pub(super) fn recessed_elevation(&self) -> Vec<BoxShadow> {
        vec![shadow(self.input_shadow, px(2.), true)]
    }
}

fn shadow(color: u32, blur_radius: Pixels, inset: bool) -> BoxShadow {
    BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), px(1.)),
        blur_radius,
        spread_radius: px(0.),
        inset,
    }
}
