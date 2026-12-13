// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! What a click selects, the crosshair at a plain point and the selection popup.

use super::{Lab, biomes::biome, features, journal::MARKER_COLORS};
use super::{Pick, markers::icon_scale};
use crate::i18n::tr;
use axlauncher_core::desktop::seed_map::{Feature, Marker};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, Context, DesignIcon, IconName, Label, Pixels, Point, SurfaceLevels,
    div, h_flex, primary_button, px, rgb, secondary_button, square_icon_button, text_input, v_flex,
};

/// The popup sits this far right of and below the selected point.
const POPUP_GAP: f32 = 14.;
const POPUP_WIDTH: f32 = 272.;
const POPUP_HEIGHT: f32 = 212.;
/// Custom markers are hit within this many pixels of their dot.
const PIN_HIT: f32 = 14.;
const CROSSHAIR: f32 = 24.;

impl Lab {
    /// Structures within 13 px (scaled with the icons) of the pointer, spawn within 14 px.
    pub(super) fn marker_at(&self, point: Point<Pixels>) -> Option<Marker> {
        let scale = icon_scale(self.camera.scale);
        let distance = |m: &Marker| {
            let delta = self.camera.screen(m.at) - point;
            f32::from(delta.x).hypot(f32::from(delta.y))
        };
        let reach = |m: &Marker| match m.kind {
            Feature::SlimeChunk => 13.,
            Feature::Spawn => 14. * scale,
            _ => 13. * scale,
        };
        let structures = self.mode == super::Mode::Structures;
        self.markers()
            .into_iter()
            .filter(|m| (structures || m.kind == Feature::Spawn) && !self.projected(*m))
            .filter(|m| distance(m) <= reach(m))
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    fn custom_at(&self, at: Point<Pixels>, cx: &axlauncher_ui::App) -> Option<(usize, [i32; 2])> {
        self.custom_markers(cx)
            .into_iter()
            .find_map(|(index, marker)| {
                let delta = self.camera.screen([marker.x, marker.z]) - at;
                let near = f32::from(delta.x).hypot(f32::from(delta.y)) <= PIN_HIT;
                near.then_some((index, [marker.x, marker.z]))
            })
    }

    /// Mirrors the original click priority: custom marker, structure, spawn, then the point.
    pub(super) fn select_at(
        &mut self,
        at: Point<Pixels>,
        window: &mut axlauncher_ui::Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.details = None;
        self.drafting = false;
        let world = self.camera.world(at).map(|v| v.floor() as i32);
        if self.chrome.measuring {
            self.measure(world);
        }
        if let Some((index, position)) = self.custom_at(at, cx) {
            self.pin = Some(position);
            self.pick = Pick::Custom(index);
            return;
        }
        if let Some(hit) = self.ore_at(at) {
            self.select_ore(hit);
            return;
        }
        let structures = self.mode == super::Mode::Structures;
        if let Some((marker, index)) = self.layout_hit(world).filter(|_| structures) {
            self.select_piece(marker, index, window, cx);
            return;
        }
        if let Some(marker) = self.marker_at(at) {
            self.select_marker(marker, window, cx);
            return;
        }
        self.pin = Some(world);
        self.pick = Pick::Point;
    }

    fn drop_marker(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.remove_marker(index, cx);
        self.pin = None;
    }

    fn open_draft(&mut self, cx: &mut Context<'_, Self>) {
        self.drafting = true;
        cx.notify();
    }

    /// The ruler takes two points; a third click starts a new measurement.
    fn measure(&mut self, at: [i32; 2]) {
        if self.ruler.len() != 1 {
            self.ruler.clear();
        }
        self.ruler.push(at);
    }

    /// A secondary click opens the marker draft at the pointer.
    pub(super) fn draft_at(&mut self, at: Point<Pixels>, cx: &mut Context<'_, Self>) {
        self.details = None;
        self.pin = Some(self.camera.world(at).map(|v| v.floor() as i32));
        self.pick = Pick::Point;
        self.drafting = true;
        cx.notify();
    }

    pub(super) fn selection_mark(&self) -> Option<AnyElement> {
        let at = self
            .pin
            .filter(|_| self.pick == Pick::Point && self.details.is_none())?;
        let center = self.camera.screen(at) - self.camera.bounds.origin;
        let half = px(CROSSHAIR / 2.);
        let glyph = |color: u32, size: f32| {
            axlauncher_ui::Icon::new(IconName::Plus)
                .absolute()
                .inset_0()
                .size(px(size))
                .text_color(rgb(color))
        };
        Some(
            div()
                .absolute()
                .left(center.x - half)
                .top(center.y - half)
                .size(px(CROSSHAIR))
                .child(glyph(0x000000, CROSSHAIR))
                .child(glyph(0xFFFFFF, CROSSHAIR - 4.).ml(px(2.)).mt(px(2.)))
                .into_any_element(),
        )
    }

    fn popup_title(&self, at: [i32; 2], cx: &Context<'_, Self>) -> (String, Option<u32>) {
        match self.pick {
            Pick::Feature(marker) => (features::marker_title(marker, cx).into(), None),
            Pick::Spawn => (tr(cx, "seed-map.spawn-point").into(), None),
            Pick::Ore(hit) => (Self::ore_title(hit, cx), None),
            Pick::Custom(index) => {
                let name = self
                    .current_entry(cx)
                    .and_then(|entry| entry.markers.get(index))
                    .map(|marker| marker.name.clone());
                (name.unwrap_or_default(), None)
            }
            Pick::Point => match self.tiles.sample(at, self.camera.level()) {
                Some(id) => {
                    let (color, key) = biome(id);
                    (tr(cx, key).into(), Some(color))
                }
                None => (tr(cx, "seed-map.location").into(), None),
            },
        }
    }

    fn popup_actions(
        &self,
        at: [i32; 2],
        window: &mut axlauncher_ui::Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let height = match self.pick {
            Pick::Ore(hit) => Some(hit.at[1]),
            _ => None,
        };
        let mut row = h_flex().mt_3().gap_2().flex_wrap();
        if self.drafting {
            row = row.child(
                primary_button("map-save-marker", false, cx)
                    .icon(DesignIcon::Pin)
                    .label(tr(cx, "seed-map.add-marker"))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.add_marker(at, window, cx)),
                    ),
            );
        }
        row = row.child(
            secondary_button("map-teleport", false, cx)
                .icon(DesignIcon::ClipboardCopy)
                .label(tr(cx, "seed-map.copy-teleport"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.copy_teleport(at, height, window, cx)
                })),
        );
        if let Pick::Custom(index) = self.pick {
            return row
                .child(
                    secondary_button("map-remove-marker", false, cx)
                        .icon(DesignIcon::Trash)
                        .label(tr(cx, "seed-map.remove-marker"))
                        .on_click(cx.listener(move |this, _, _, cx| this.drop_marker(index, cx))),
                )
                .into_any_element();
        }
        if !self.drafting {
            row = row.child(
                secondary_button("map-draft-marker", false, cx)
                    .icon(IconName::Plus)
                    .label(tr(cx, "seed-map.add-marker"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_draft(cx))),
            );
        }
        if let Pick::Ore(hit) = self.pick {
            row = row.child(self.mined_toggle(hit, window, cx));
        }
        row.into_any_element()
    }

    fn draft_fields(&self, cx: &Context<'_, Self>) -> AnyElement {
        let swatches = MARKER_COLORS.map(|color| self.swatch(color, cx));
        v_flex()
            .mt_3()
            .gap_2()
            .child(
                text_input(&self.marker_name, false, cx)
                    .id("map-marker-name")
                    .w_full(),
            )
            .child(h_flex().gap_1p5().children(swatches))
            .into_any_element()
    }

    fn popup_heading(&self, at: [i32; 2], cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let (title, dot) = self.popup_title(at, cx);
        let mut coords = match self.pick {
            Pick::Ore(hit) => format!("X {}, Y {}, Z {}", at[0], hit.at[1], at[1]),
            _ => format!("X {}, Z {}", at[0], at[1]),
        };
        if dot.is_some() {
            coords.push_str(&format!(" · {}", tr(cx, "seed-map.biome-tag")));
        }
        let close = square_icon_button(
            "map-popup-close",
            IconName::Close,
            tr(cx, "seed-map.close-panel"),
            false,
            cx,
        )
        .on_click(cx.listener(|this, _, _, cx| this.close_popup(cx)));
        let swatch = dot.map(|color| {
            div()
                .size(px(10.))
                .rounded_full()
                .border_1()
                .border_color(surfaces.border)
                .bg(rgb(color))
        });
        let title = h_flex().gap(px(6.)).children(swatch).child(
            Label::new(title)
                .text_sm()
                .font_weight(axlauncher_ui::FontWeight::BOLD)
                .truncate(),
        );
        h_flex()
            .items_start()
            .justify_between()
            .gap_3()
            .child(
                v_flex().min_w_0().child(title).child(
                    Label::new(coords)
                        .text_xs()
                        .text_color(cx.theme().muted_foreground),
                ),
            )
            .child(close)
            .into_any_element()
    }

    fn close_popup(&mut self, cx: &mut Context<'_, Self>) {
        self.pin = None;
        self.drafting = false;
        cx.notify();
    }

    /// Keeps the popup beside the point and inside the map, like the original placement.
    fn popup_origin(&self, at: [i32; 2]) -> Option<(f32, f32)> {
        let screen = self.camera.screen(at);
        if !self.camera.bounds.dilate(px(24.)).contains(&screen) {
            return None;
        }
        let local = screen - self.camera.bounds.origin;
        let size = self.camera.bounds.size;
        let left = (f32::from(local.x) + POPUP_GAP)
            .min(f32::from(size.width) - POPUP_WIDTH - 14.)
            .max(8.);
        let top = (f32::from(local.y) + POPUP_GAP)
            .min(f32::from(size.height) - POPUP_HEIGHT - 14.)
            .max(8.);
        Some((left, top))
    }

    pub(super) fn selection_popup(
        &self,
        window: &mut axlauncher_ui::Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let at = self.pin.filter(|_| self.details.is_none())?;
        let (left, top) = self.popup_origin(at)?;
        let ore = match self.pick {
            Pick::Ore(hit) => Some(hit),
            _ => None,
        };
        let surfaces = SurfaceLevels::current(cx);
        let popup = div()
            .id("map-popup")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(POPUP_WIDTH))
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.raised)
            .shadow(surfaces.float_shadow(cx))
            .occlude()
            .child(self.popup_heading(at, cx))
            .when_some(ore, |popup, hit| popup.child(self.ore_details(hit, cx)))
            .when(self.drafting, |popup| popup.child(self.draft_fields(cx)))
            .child(self.popup_actions(at, window, cx));
        Some(popup.into_any_element())
    }
}
