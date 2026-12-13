// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The map display mode and the strip's mode switch.

use super::{Lab, Mode};
use crate::i18n::tr;
use axlauncher_core::desktop::seed_map::Dimension;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, Context, DesignIcon, SurfaceLevels, Window, div, h_flex, px,
    quiet_tooltip,
};

const MODES: [(Mode, DesignIcon, &str); 3] = [
    (
        Mode::Structures,
        DesignIcon::Landmark,
        "seed-map.mode.structures",
    ),
    (Mode::Ores, DesignIcon::Pickaxe, "seed-map.mode.ores"),
    (
        Mode::Underground,
        DesignIcon::Layers,
        "seed-map.underground-mode",
    ),
];
/// Unavailable modes stay visible but inert.
const DISABLED_OPACITY: f32 = 0.5;

impl Lab {
    fn mode_available(&self, mode: Mode, cx: &axlauncher_ui::App) -> bool {
        match mode {
            Mode::Structures => true,
            Mode::Ores => self.ores_supported(),
            Mode::Underground => self.underground_layers(cx) != 0,
        }
    }

    pub(super) fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<'_, Self>) {
        if mode == self.mode || !self.mode_available(mode, cx) {
            return;
        }
        if mode == Mode::Ores && self.dimension == Dimension::End {
            self.select_dimension(Dimension::Overworld, window, cx);
        }
        self.mode = mode;
        self.close_analysis();
        self.pick = super::Pick::Point;
        self.pin = None;
        self.details = None;
        self.ensure_ore_selection(cx);
        self.refresh(cx);
    }

    /// Leaves a mode that the selected release or dimension no longer supports.
    pub(super) fn fit_mode(&mut self, cx: &axlauncher_ui::App) {
        if !self.mode_available(self.mode, cx) {
            self.mode = Mode::Structures;
        }
    }

    pub(super) fn underground_mode(&self) -> bool {
        self.mode == Mode::Underground
    }

    pub(super) fn heading_key(&self) -> &'static str {
        match self.mode {
            Mode::Structures => "seed-map.layers",
            Mode::Ores => "seed-map.ore-layers",
            Mode::Underground => "seed-map.underground-mode",
        }
    }

    pub(super) fn mode_switch(&self, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let mut row = h_flex()
            .gap(px(3.))
            .p(px(3.))
            .rounded_sm()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.card);
        for (index, &(mode, icon, key)) in MODES.iter().enumerate() {
            row = row.child(self.mode_button(index, mode, icon, key, cx));
        }
        row.into_any_element()
    }

    fn mode_button(
        &self,
        index: usize,
        mode: Mode,
        icon: DesignIcon,
        key: &'static str,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let active = self.mode == mode;
        let available = self.mode_available(mode, cx);
        let button = h_flex()
            .id(("map-mode", index))
            .h_7()
            .px_2()
            .gap_1()
            .rounded_sm()
            .text_xs()
            .font_weight(axlauncher_ui::FontWeight::SEMIBOLD)
            .child(axlauncher_ui::Icon::new(icon).size_3p5())
            .child(tr(cx, key));
        let button = if active {
            button
                .bg(cx.theme().primary)
                .text_color(cx.theme().primary_foreground)
        } else if available {
            button
                .cursor_pointer()
                .hover(|b| b.bg(surfaces.raised))
                .on_click(cx.listener(move |this, _, window, cx| this.set_mode(mode, window, cx)))
        } else {
            button.opacity(DISABLED_OPACITY)
        };
        let blocked = !available && mode == Mode::Ores;
        div()
            .child(button.when(blocked, |button| {
                let text = tr(cx, "seed-map.ores-require-modern");
                button.tooltip(move |window, cx| quiet_tooltip(text, window, cx))
            }))
            .into_any_element()
    }
}
