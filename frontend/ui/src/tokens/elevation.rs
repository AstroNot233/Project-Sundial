// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Surface colors and elevations derived from a palette's [`Colors`].

use super::{Colors, shadow, shadow_offset};
use crate::{BoxShadow, Hsla, px, rgb};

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
