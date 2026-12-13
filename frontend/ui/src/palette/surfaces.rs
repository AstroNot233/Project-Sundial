// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Stacked work surfaces for dense tool pages such as the seed map.

use crate::{ActiveTheme, App, BoxShadow, Hsla, Palette, rgb};
use gpui_kit::component::Colorize;

/// Five elevation steps, from the page floor to floating overlays.
#[derive(Clone, Copy)]
pub struct SurfaceLevels {
    pub floor: Hsla,
    pub card: Hsla,
    pub raised: Hsla,
    pub overlay: Hsla,
    pub border: Hsla,
    pub accent_soft: Hsla,
    pub accent_text: Hsla,
}

/// How far a card sits between the page floor and the raised toolbar tone.
const CARD_MIX: f32 = 0.45;

impl SurfaceLevels {
    pub fn current(cx: &App) -> Self {
        let colors = Palette::current(cx).colors();
        let floor = cx.theme().background;
        let raised: Hsla = rgb(colors.toolbar).into();
        Self {
            floor,
            card: raised.mix_oklab(floor, CARD_MIX),
            raised,
            overlay: rgb(colors.menu_bg).into(),
            border: cx.theme().border,
            accent_soft: rgb(colors.accent_soft).into(),
            accent_text: rgb(colors.accent_text).into(),
        }
    }

    /// The drop shadow under floating map controls.
    pub fn float_shadow(self, cx: &App) -> Vec<BoxShadow> {
        Palette::current(cx).colors().menu_elevation()
    }
}
