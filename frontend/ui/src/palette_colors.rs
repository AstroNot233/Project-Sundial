// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Text, surface and elevation colors for the launcher palettes.

use crate::{
    BoxShadow, Hsla, Pixels, px, rgb,
    tokens::{shadow, shadow_offset},
};

pub(crate) struct Colors {
    pub(crate) foreground: &'static str,
    pub(crate) muted_text: &'static str,
    pub(crate) primary: &'static str,
    pub(crate) on_primary: &'static str,
    pub(crate) secondary: &'static str,
    pub(crate) secondary_hover: &'static str,
    /// The hairline around Kit's default buttons and plain fields.
    pub(crate) control_border: &'static str,
    pub(crate) focus: &'static str,
    pub(crate) selected_tab: &'static str,
    pub(crate) toolbar: u32,
    pub(crate) icon_button_foreground: u32,
    pub(crate) accent_soft: u32,
    pub(crate) accent_text: u32,
    pub(crate) nav_selected: u32,
    pub(crate) glass: u32,
    pub(crate) tag: u32,
    pub(crate) amber: u32,
    pub(crate) amber_fill: u32,
    pub(crate) teal: u32,
    pub(crate) teal_fill: u32,
    pub(crate) icon_button_hover: u32,
    pub(crate) switch_track: &'static str,
    pub(crate) switch_off_thumb: u32,
    pub(crate) surface: u32,
    pub(crate) menu: &'static str,
    pub(crate) menu_highlight: &'static str,
    pub(crate) menu_bg: u32,
    pub(crate) menu_selected_bg: u32,
    pub(crate) menu_hover: u32,
    pub(crate) menu_separator: u32,
    pub(crate) menu_section: u32,
    pub(crate) menu_danger: u32,
    pub(crate) menu_accent: u32,
    pub(crate) menu_search_bg: u32,
    pub(crate) menu_checkbox_tick: u32,
    pub(crate) menu_picker_well: u32,
    pub(crate) menu_inner_highlight: Option<u32>,
    pub(crate) menu_shadow_far: u32,
    pub(crate) menu_shadow_near: u32,
    menu_picker_well_inner: u32,
    chip_highlight: u32,
    chip_shadow: u32,
    menu_picker_well_inner_blur: Pixels,
    menu_picker_well_drop: Option<u32>,
    pub(crate) progress_track: u32,
    chrome: &'static str,
    field: &'static str,
    recessed: u32,
    primary_highlight: u32,
    primary_shadow: u32,
    secondary_highlight: u32,
    secondary_shadow: Option<u32>,
    secondary_outline: Option<u32>,
    tag_highlight: u32,
    input_shadow: u32,
    glass_highlight: u32,
    glass_shadow: u32,
    glass_blur: Pixels,
    edge_drop: Pixels,
}

pub(super) const DARK: Colors = Colors {
    foreground: "#EBECF4",
    muted_text: "#A4A7BB",
    primary: "#F066A4",
    on_primary: "#1E1418",
    secondary: "#3F4259",
    secondary_hover: "#484C66",
    control_border: "#FFFFFF14",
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
    secondary_outline: None,
    tag_highlight: 0xFFFFFF12,
    input_shadow: 0x00000047,
    glass_highlight: 0xFFFFFF12,
    glass_shadow: 0x00000059,
    glass_blur: px(24.),
    edge_drop: px(8.),
};

pub(super) const LIGHT: Colors = Colors {
    foreground: "#1D2025",
    muted_text: "#5D626C",
    primary: "#D6538C",
    // White lettering in the mockup falls below 4.5:1 on this pink.
    on_primary: "#1E1418",
    secondary: "#FFFFFF",
    secondary_hover: "#FFFFFF",
    control_border: "#00000014",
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
    // A white button on the light page needs a hairline beside the mockup's drop.
    secondary_shadow: Some(0x00000017),
    secondary_outline: Some(0x00000014),
    tag_highlight: 0xFFFFFFD9,
    input_shadow: 0x00000014,
    glass_highlight: 0xFFFFFFE6,
    glass_shadow: 0x1E233224,
    glass_blur: px(20.),
    edge_drop: px(6.),
};

impl Colors {
    pub(crate) fn chrome(&self) -> &'static str {
        self.chrome
    }

    pub(crate) fn field(&self) -> &'static str {
        self.field
    }

    pub(crate) fn recessed(&self) -> Hsla {
        rgb(self.recessed).into()
    }

    pub(crate) fn primary_elevation(&self) -> Vec<BoxShadow> {
        vec![
            shadow(self.primary_shadow, px(2.), false),
            shadow(self.primary_highlight, px(0.), true),
        ]
    }

    pub(crate) fn secondary_elevation(&self) -> Vec<BoxShadow> {
        self.secondary_outline
            .into_iter()
            .map(outline)
            .chain(
                self.secondary_shadow
                    .map(|color| shadow(color, px(2.), false)),
            )
            .chain([shadow(self.secondary_highlight, px(0.), true)])
            .collect()
    }

    /// The lift of a selected filter chip.
    pub(crate) fn selected_chip_elevation(&self) -> Vec<BoxShadow> {
        vec![
            shadow(self.chip_shadow, px(2.), false),
            shadow(self.chip_highlight, px(0.), true),
        ]
    }

    /// The top highlight alone, for raised bands and selected tiles without a drop shadow.
    pub(crate) fn highlight_elevation(&self) -> Vec<BoxShadow> {
        vec![shadow(self.secondary_highlight, px(0.), true)]
    }

    pub(crate) fn recessed_elevation(&self) -> Vec<BoxShadow> {
        vec![shadow(self.input_shadow, px(2.), true)]
    }

    pub(crate) fn tag_elevation(&self) -> Vec<BoxShadow> {
        vec![shadow(self.tag_highlight, px(0.), true)]
    }

    pub(crate) fn glass_elevation(&self) -> Vec<BoxShadow> {
        vec![
            shadow(self.glass_shadow, self.glass_blur, false),
            shadow(self.glass_highlight, px(0.), true),
        ]
    }

    /// The floating edge rail's glass lift, dropped further than a glass button's.
    pub(crate) fn edge_elevation(&self) -> Vec<BoxShadow> {
        vec![
            shadow_offset(self.glass_shadow, self.edge_drop, self.glass_blur, false),
            shadow(self.glass_highlight, px(0.), true),
        ]
    }

    pub(crate) fn menu_elevation(&self) -> Vec<BoxShadow> {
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

    pub(crate) fn menu_recessed_elevation(&self) -> Vec<BoxShadow> {
        vec![shadow(self.input_shadow, px(1.), true)]
    }

    /// The picker well's recess at the list rows' unhalved blur radius.
    pub(crate) fn list_well_elevation(&self) -> Vec<BoxShadow> {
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

    pub(crate) fn menu_picker_well_elevation(&self) -> Vec<BoxShadow> {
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

/// A 1px ring that traces a surface's edge without changing its layout.
fn outline(color: u32) -> BoxShadow {
    BoxShadow {
        color: crate::rgba(color).into(),
        offset: crate::point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: false,
    }
}
