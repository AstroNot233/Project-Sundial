// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Close-up structure layouts: piece footprints drawn on the map and labelled badges.

use super::{Lab, features, markers::icon_scale};
use axlauncher_core::desktop::seed_map::{Feature, Marker, Part, Renderer, World};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, AppContext, Bounds, Context, Label, SurfaceLevels, Window, div,
    fill, img, px, rgb,
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Layouts appear at 2 blocks per pixel or closer, like the original map.
pub(super) const LAYOUT_MAX_SCALE: f64 = 2.;
/// Structures this many blocks outside the view still load, so panning reveals them at once.
const LOOKAHEAD: f64 = 256.;
const LAYOUT_LIMIT: usize = 128;
const PIECE: u32 = 0x4F9CFF;
const PIECE_SELECTED: u32 = 0xFF9A3C;
const PIECE_PORTAL: u32 = 0x1BD96A;
/// Badge geometry from the original overlay.
const BADGE_HEIGHT: f32 = 36.;
const BADGE_MIN_Y: f32 = 32.;
const BADGE_SIDE_INSET: f32 = 56.;

enum Entry {
    Pending,
    Ready(Arc<[Part]>),
    Failed,
}

#[derive(Default)]
pub(super) struct MapLayouts {
    entries: HashMap<Marker, Entry>,
    world: Option<World>,
    busy: bool,
}

struct Badge {
    marker: Marker,
    x: f32,
    y: f32,
    width: f32,
}

impl MapLayouts {
    fn ready(&self, marker: Marker) -> Option<&Arc<[Part]>> {
        match self.entries.get(&marker) {
            Some(Entry::Ready(parts)) if !parts.is_empty() => Some(parts),
            _ => None,
        }
    }

    fn retain_nearby(&mut self, candidates: &[Marker]) {
        let nearby: HashSet<_> = candidates.iter().copied().collect();
        self.entries
            .retain(|marker, entry| nearby.contains(marker) || matches!(entry, Entry::Pending));
    }
}

fn layout_extent(parts: &[Part]) -> ([i32; 2], [i32; 2]) {
    let min = parts.iter().fold([i32::MAX; 2], |m, p| {
        [m[0].min(p.min[0]), m[1].min(p.min[2])]
    });
    let max = parts.iter().fold([i32::MIN; 2], |m, p| {
        [m[0].max(p.max[0] + 1), m[1].max(p.max[2] + 1)]
    });
    (min, max)
}

impl Lab {
    fn layouts_visible(&self) -> bool {
        self.camera.scale <= LAYOUT_MAX_SCALE
    }

    /// Whether a structure is drawn as its layout instead of its icon.
    pub(super) fn projected(&self, marker: Marker) -> bool {
        self.layouts_visible() && self.layouts.ready(marker).is_some()
    }

    fn layout_candidates(&self) -> Vec<Marker> {
        if !self.layouts_visible() {
            return Vec::new();
        }
        let [left, top] = self.camera.world(self.camera.bounds.origin);
        let [right, bottom] = self.camera.world(self.camera.bounds.bottom_right());
        let level = self.camera.level();
        let inside = |m: &Marker| {
            let [x, z] = m.at.map(f64::from);
            x >= left - LOOKAHEAD
                && x <= right + LOOKAHEAD
                && z >= top - LOOKAHEAD
                && z <= bottom + LOOKAHEAD
        };
        let [cx, cz] = self.camera.center;
        let mut found = self
            .tiles
            .iter()
            .filter(|(key, _)| key.scale == level && !key.preview)
            .flat_map(|(_, tile)| tile.markers.iter().copied())
            .filter(|m| !matches!(m.kind, Feature::SlimeChunk | Feature::Spawn))
            .filter(inside)
            .collect::<Vec<_>>();
        let distance = |m: &Marker| (f64::from(m.at[0]) - cx).hypot(f64::from(m.at[1]) - cz);
        found.sort_by(|a, b| distance(a).total_cmp(&distance(b)).then(a.cmp(b)));
        found.dedup();
        found.truncate(LAYOUT_LIMIT);
        found
    }

    /// Loads one missing layout at a time, nearest to the view centre first.
    pub(super) fn request_layouts(&mut self, cx: &mut Context<'_, Self>) {
        if self.layouts.world != self.world {
            self.layouts = MapLayouts {
                world: self.world,
                ..MapLayouts::default()
            };
        }
        let (Some(world), Some(root)) = (self.world, self.root.clone()) else {
            return;
        };
        let candidates = self.layout_candidates();
        self.layouts.retain_nearby(&candidates);
        if self.layouts.busy {
            return;
        }
        let Some(marker) = candidates
            .into_iter()
            .find(|m| !self.layouts.entries.contains_key(m))
        else {
            return;
        };
        self.layouts.entries.insert(marker, Entry::Pending);
        self.layouts.busy = true;
        let job = cx.background_spawn(async move {
            Renderer::acquire(0)
                .map_err(|e| format!("{e:?}"))?
                .structure(&root, world, marker)
                .await
                .map(|layout| layout.parts)
        });
        cx.spawn(async move |view, cx| {
            let result = job.await;
            let update = view.update(cx, |lab, cx| lab.layout_loaded(world, marker, result, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Seed map closed"));
        })
        .detach();
    }

    fn layout_loaded(
        &mut self,
        world: World,
        marker: Marker,
        result: Result<Vec<Part>, String>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.layouts.world != Some(world) {
            return;
        }
        self.layouts.busy = false;
        let entry = match result {
            Ok(parts) => Entry::Ready(Arc::from(parts)),
            Err(error) => {
                tracing::debug!(%error, "Structure layout unavailable");
                Entry::Failed
            }
        };
        self.layouts.entries.insert(marker, entry);
        cx.notify();
        self.request_layouts(cx);
    }

    fn ready_layouts(&self) -> Vec<(Marker, Arc<[Part]>)> {
        self.layout_candidates()
            .into_iter()
            .filter_map(|m| self.layouts.ready(m).map(|layout| (m, layout.clone())))
            .collect()
    }

    /// Selects the next overlapping piece under the pointer, cycling like the original map.
    pub(super) fn layout_hit(&self, at: [i32; 2]) -> Option<(Marker, usize)> {
        if !self.layouts_visible() {
            return None;
        }
        let focused = self.focused_part();
        self.ready_layouts()
            .into_iter()
            .find_map(|(marker, layout)| {
                let current = focused.filter(|_| self.selected_marker() == Some(marker));
                next_piece(&layout, at, current).map(|index| (marker, index))
            })
    }

    pub(super) fn paint_layouts(&self, window: &mut Window, _: &App) {
        if !self.layouts_visible() {
            return;
        }
        let focused = self.focused_part();
        for (marker, layout) in self.ready_layouts() {
            let selected = focused.filter(|_| self.selected_marker() == Some(marker));
            self.paint_pieces(&layout, selected, window);
        }
    }

    fn paint_pieces(&self, parts: &[Part], selected: Option<usize>, window: &mut Window) {
        let pieces = parts.iter().enumerate().map(|(index, part)| {
            let rect = Bounds::from_corners(
                self.camera.screen([part.min[0], part.min[2]]),
                self.camera.screen([part.max[0] + 1, part.max[2] + 1]),
            );
            (rect, piece_style(selected == Some(index), part.portal))
        });
        for (rect, (color, alpha, line)) in
            pieces.filter(|(rect, _)| rect.intersects(&self.camera.bounds))
        {
            window.paint_quad(
                fill(rect, rgb(color).opacity(alpha))
                    .border_widths(px(line))
                    .border_color(rgb(color)),
            );
        }
    }

    fn badge_extent(&self, parts: &[Part]) -> Option<(f32, f32)> {
        let size = self.camera.bounds.size;
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        let (min, max) = layout_extent(parts);
        let low = self.camera.screen(min) - self.camera.bounds.origin;
        let high = self.camera.screen(max) - self.camera.bounds.origin;
        let (left, top) = (f32::from(low.x), f32::from(low.y));
        let outside =
            f32::from(high.x) < 0. || left > width || f32::from(high.y) < 0. || top > height;
        (!outside).then_some((left, top))
    }

    fn badges(&self) -> Vec<Badge> {
        let size = self.camera.bounds.size;
        let (view_width, view_height) = (f32::from(size.width), f32::from(size.height));
        let width = (view_width - 112.).clamp(80., 176.);
        let max_y = (view_height - 76.).max(BADGE_MIN_Y);
        let mut badges: Vec<Badge> = Vec::new();
        let placed = self
            .ready_layouts()
            .into_iter()
            .filter_map(|(marker, layout)| {
                self.badge_extent(&layout).map(|extent| (marker, extent))
            });
        for (marker, (left, top)) in placed {
            let x = left
                .min(view_width - width - BADGE_SIDE_INSET)
                .max(BADGE_SIDE_INSET);
            let y = place_badge(
                &badges,
                x,
                width,
                (top - 40.).clamp(BADGE_MIN_Y, max_y),
                max_y,
            );
            badges.push(Badge {
                marker,
                x,
                y,
                width,
            });
        }
        badges
    }

    pub(super) fn structure_badges(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        if !self.layouts_visible() {
            return Vec::new();
        }
        self.badges()
            .into_iter()
            .enumerate()
            .map(|(index, badge)| self.badge(index, badge, cx))
            .collect()
    }

    fn badge(&self, index: usize, badge: Badge, cx: &Context<'_, Self>) -> AnyElement {
        let surfaces = SurfaceLevels::current(cx);
        let icon_side = px(20. * icon_scale(self.camera.scale));
        let marker = badge.marker;
        let selected = self.selected_marker() == Some(marker);
        let icon = self
            .icons
            .get(marker)
            .map(|icon| img(icon).size(icon_side).flex_shrink_0());
        div()
            .id(("map-badge", index))
            .absolute()
            .left(px(badge.x))
            .top(px(badge.y))
            .w(px(badge.width))
            .h_8()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .rounded_lg()
            .border_1()
            .border_color(surfaces.border)
            .bg(surfaces.overlay)
            .shadow_md()
            .text_xs()
            .font_weight(axlauncher_ui::FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(|b| b.bg(surfaces.raised))
            .when(selected, |b| b.border_2().border_color(cx.theme().primary))
            .occlude()
            .on_click(
                cx.listener(move |this, _, window, cx| this.select_marker(marker, window, cx)),
            )
            .children(icon)
            .child(Label::new(features::marker_title(marker, cx)).truncate())
            .into_any_element()
    }
}

fn piece_style(selected: bool, portal: bool) -> (u32, f32, f32) {
    match (selected, portal) {
        (true, _) => (PIECE_SELECTED, 0.35, 2.),
        (false, true) => (PIECE_PORTAL, 0.3, 2.),
        (false, false) => (PIECE, 0.2, 1.),
    }
}

fn covers(part: &axlauncher_core::desktop::seed_map::Part, [x, z]: [i32; 2]) -> bool {
    (part.min[0]..=part.max[0]).contains(&x) && (part.min[2]..=part.max[2]).contains(&z)
}

/// Overlapping pieces are ordered smallest first; a repeat click advances to the next.
fn next_piece(parts: &[Part], at: [i32; 2], current: Option<usize>) -> Option<usize> {
    let mut hits = parts
        .iter()
        .enumerate()
        .filter(|(_, part)| covers(part, at))
        .map(|(index, p)| (index, (p.max[0] - p.min[0] + 1) * (p.max[2] - p.min[2] + 1)))
        .collect::<Vec<_>>();
    hits.sort_by_key(|&(index, area)| (area, index));
    let position = current.and_then(|f| hits.iter().position(|(index, _)| *index == f));
    let next = position.map_or(0, |p| (p + 1) % hits.len().max(1));
    hits.get(next).map(|&(index, _)| index)
}
fn place_badge(badges: &[Badge], x: f32, width: f32, wanted: f32, max_y: f32) -> f32 {
    let overlaps = |top: f32| {
        badges.iter().any(|b| {
            x < b.x + b.width + 4.
                && x + width + 4. > b.x
                && top < b.y + BADGE_HEIGHT
                && top + BADGE_HEIGHT > b.y
        })
    };
    if !overlaps(wanted) {
        return wanted;
    }
    let mut candidates = badges
        .iter()
        .flat_map(|b| [b.y + BADGE_HEIGHT, b.y - BADGE_HEIGHT])
        .filter(|top| (BADGE_MIN_Y..=max_y).contains(top) && !overlaps(*top))
        .collect::<Vec<_>>();
    candidates.sort_by(|a, b| (a - wanted).abs().total_cmp(&(b - wanted).abs()));
    candidates.first().copied().unwrap_or(wanted)
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/lab/src/lab/canvas/layouts.rs"]
mod tests;
