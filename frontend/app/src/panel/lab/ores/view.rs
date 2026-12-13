// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Ore toggles, the checklist with its Y range, map candidates and the popup details.

use super::ores::{Hit, definition, label_key, y_range};
use crate::i18n::tr;
use crate::panel::lab::Lab;
use axlauncher_core::desktop::seed_map::{history::SeedHistory, ores::OreKind};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, AppContext, CheckboxState, Context, Entity, Label, SliderEvent,
    SliderState, SurfaceLevels, Window, div, h_flex, img, px, quiet_checkbox, quiet_tooltip,
    v_flex,
};

const TOGGLE_SIDE: f32 = 40.;
const NAMED_TOGGLE: f32 = 128.;
const TOGGLE_ICON: f32 = 24.;

/// The two Y sliders and the range they were built for.
pub(in crate::panel::lab) struct RangeSliders {
    bounds: [i32; 2],
    min: Entity<SliderState>,
    max: Entity<SliderState>,
}

fn range_slider(bounds: [i32; 2], value: i32, cx: &mut App) -> Entity<SliderState> {
    let state = SliderState::new()
        .min(bounds[0] as f32)
        .max(bounds[1] as f32)
        .step(1.)
        .default_value(value as f32);
    cx.new(|_| state)
}

fn toggle_key(history: &mut SeedHistory, seed: &str, key: [i32; 4]) {
    let Some(entry) = history.entry_mut(seed) else {
        return;
    };
    match entry.mined.iter().position(|mined| *mined == key) {
        Some(index) => drop(entry.mined.remove(index)),
        None => entry.mined.push(key),
    }
}

impl Lab {
    /// Selects the first available ore when none of the current dimension's ores is selected.
    pub(super) fn ensure_ore_selection(&mut self, cx: &axlauncher_ui::App) {
        let available = self.available_ores(cx);
        self.filter.ensure_selection(&available);
    }

    pub(in crate::panel::lab) fn mined(&self, cx: &App) -> Vec<[i32; 4]> {
        self.current_entry(cx)
            .map(|entry| entry.mined.clone())
            .unwrap_or_default()
    }

    pub(in crate::panel::lab) fn toggle_mined(&mut self, hit: Hit, cx: &mut Context<'_, Self>) {
        let seed = self.seed_text(cx);
        self.edit_history(move |history| toggle_key(history, &seed, hit.key()), cx);
    }

    pub(in crate::panel::lab) fn toggle_ore(&mut self, kind: OreKind, cx: &mut Context<'_, Self>) {
        self.filter.toggle(kind);
        self.refresh(cx);
    }

    /// Select all, clear, or restore the default diamond selection.
    pub(in crate::panel::lab) fn bulk_ores(&mut self, action: u8, cx: &mut Context<'_, Self>) {
        let available = self.available_ores(cx);
        self.filter.bulk(action, available);
        self.refresh(cx);
    }

    pub(in crate::panel::lab) fn ore_toggle(
        &self,
        kind: OreKind,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let selected = self.filter.includes(kind);
        let surfaces = SurfaceLevels::current(cx);
        let named = self.chrome.names;
        let label = tr(cx, label_key(kind));
        div()
            .id(("map-ore", usize::from(kind.index())))
            .h(px(TOGGLE_SIDE))
            .when(named, |b| {
                b.min_w(px(NAMED_TOGGLE)).px(px(10.)).justify_start()
            })
            .when(!named, |b| b.w(px(TOGGLE_SIDE)).justify_center())
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .border_1()
            .when(selected, |b| {
                b.bg(cx.theme().primary.opacity(0.85))
                    .border_color(cx.theme().primary)
            })
            .when(!selected, |b| {
                b.bg(surfaces.overlay)
                    .border_color(surfaces.border)
                    .hover(|b| b.bg(surfaces.raised))
            })
            .tooltip(move |window, cx| quiet_tooltip(label, window, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_ore(kind, cx)))
            .when_some(self.ore_art.button(kind), |b, icon| {
                b.child(img(icon).size(px(TOGGLE_ICON)).flex_shrink_0())
            })
            .when(named, |b| b.child(Label::new(label).text_xs().truncate()))
            .into_any_element()
    }

    pub(in crate::panel::lab) fn ore_check_row(
        &self,
        kind: OreKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let state = if self.filter.includes(kind) {
            CheckboxState::Checked
        } else {
            CheckboxState::Unchecked
        };
        let toggle = cx.listener(move |this, _: &(), _, cx| this.toggle_ore(kind, cx));
        let [low, high] = definition(kind).y;
        let index = usize::from(kind.index());
        h_flex()
            .id(("map-ore-row", index))
            .gap_2()
            .p(px(5.))
            .rounded_sm()
            .min_w_0()
            .when_some(self.ore_art.button(kind), |row, icon| {
                row.child(img(icon).size(px(22.)).flex_shrink_0())
            })
            .child(
                quiet_checkbox(
                    ("map-ore-check", index),
                    tr(cx, label_key(kind)),
                    state,
                    false,
                    window,
                    cx,
                )
                .on_change(move |_, _, window, cx| toggle(&(), window, cx)),
            )
            .child(
                Label::new(format!("Y {low}~{high}"))
                    .id(("map-ore-span", index))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            )
            .into_any_element()
    }

    /// Rebuilds the sliders when the selected ores change the reachable Y span.
    pub(in crate::panel::lab) fn sync_range_sliders(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let bounds = y_range(&self.filter.active(&self.available_ores(cx)));
        if self
            .ore_sliders
            .as_ref()
            .is_some_and(|sliders| sliders.bounds == bounds)
        {
            return;
        }
        let [low, high] = self.filter.y_bounds(&self.available_ores(cx));
        let (min, max) = (
            range_slider(bounds, low, cx),
            range_slider(bounds, high, cx),
        );
        cx.subscribe_in(&min, window, |this, _, event, window, cx| {
            this.range_moved(true, event, window, cx)
        })
        .detach();
        cx.subscribe_in(&max, window, |this, _, event, window, cx| {
            this.range_moved(false, event, window, cx)
        })
        .detach();
        self.ore_sliders = Some(RangeSliders { bounds, min, max });
    }

    fn range_moved(
        &mut self,
        lower: bool,
        event: &SliderEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
        let value = value.start().round() as i32;
        let [low, high] = self.filter.y_bounds(&self.available_ores(cx));
        self.filter.set_bound(lower, value, [low, high]);
        self.pin_slider_values(window, cx);
        self.rebuild_ores(cx);
        cx.notify();
    }

    /// Pushes a clamped range back so one thumb cannot pass the other.
    fn pin_slider_values(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let [low, high] = self.filter.y_bounds(&self.available_ores(cx));
        let Some(sliders) = &self.ore_sliders else {
            return;
        };
        let moved = [(&sliders.min, low), (&sliders.max, high)]
            .into_iter()
            .filter(|(slider, value)| slider.read(cx).value().start().round() as i32 != *value)
            .map(|(slider, value)| (slider.clone(), value))
            .collect::<Vec<_>>();
        for (slider, value) in moved {
            slider.update(cx, |slider, cx| slider.set_value(value as f32, window, cx));
        }
    }

    pub(in crate::panel::lab) fn reset_ore_range(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.filter.reset_range();
        self.pin_slider_values(window, cx);
        self.rebuild_ores(cx);
        cx.notify();
    }

    pub(in crate::panel::lab) fn ore_range(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let sliders = self.ore_sliders.as_ref()?;
        let [low, high] = self.filter.y_bounds(&self.available_ores(cx));
        let heading = h_flex()
            .gap_2()
            .child(
                Label::new(tr(cx, "seed-map.ore-y-range"))
                    .text_sm()
                    .font_weight(axlauncher_ui::FontWeight::BOLD),
            )
            .child(
                Label::new(format!("Y {low} - {high}"))
                    .id("map-ore-range-text")
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(div().flex_1())
            .child(
                axlauncher_ui::secondary_button("map-ore-range-reset", false, cx)
                    .label(tr(cx, "seed-map.reset-y-range"))
                    .on_click(cx.listener(|this, _, window, cx| this.reset_ore_range(window, cx))),
            );
        let row = |key: &'static str, slider: &Entity<SliderState>| {
            h_flex()
                .id(key)
                .gap_3()
                .child(Label::new(tr(cx, key)).text_xs().w(px(72.)).flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .child(axlauncher_ui::Slider::new(slider).accessibility_label(tr(cx, key))),
                )
        };
        Some(
            v_flex()
                .id("map-ore-range")
                .gap_2()
                .p(px(10.))
                .rounded_sm()
                .border_1()
                .border_color(SurfaceLevels::current(cx).border)
                .child(heading)
                .child(row("seed-map.ore-min-y", &sliders.min))
                .child(row("seed-map.ore-max-y", &sliders.max))
                .into_any_element(),
        )
    }
}
