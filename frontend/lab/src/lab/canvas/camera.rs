// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Camera coordinates stay in double precision even at the world border.

use super::Lab;
use axlauncher_core::desktop::seed_map::{Region, TILE_SIZE, WORLD_LIMIT};
use axlauncher_ui::{Bounds, Context, Pixels, Point, Window, point, px, size};

pub(super) const MIN_SCALE: f64 = 1. / 16.;
pub(super) const MAX_SCALE: f64 = 256.;

#[derive(Clone, Copy)]
pub(super) struct Camera {
    pub center: [f64; 2],
    pub scale: f64,
    pub bounds: Bounds<Pixels>,
    pub density: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: [0.; 2],
            scale: 4.,
            bounds: Bounds::default(),
            density: 1.,
        }
    }
}

impl Camera {
    pub fn level(self) -> i32 {
        let step = self.scale / f64::from(self.density);
        let area = f64::from(f32::from(self.bounds.size.width))
            * f64::from(f32::from(self.bounds.size.height));
        let min_span = self.scale * (area / 128.).sqrt();
        [1, 4, 16, 64, 256]
            .into_iter()
            .find(|&level| {
                f64::from(level) >= step / 2. && f64::from(level * TILE_SIZE) >= min_span
            })
            .unwrap_or(256)
    }

    pub fn world(self, position: Point<Pixels>) -> [f64; 2] {
        let delta = position - self.bounds.center();
        [
            self.center[0] + f64::from(f32::from(delta.x)) * self.scale,
            self.center[1] + f64::from(f32::from(delta.y)) * self.scale,
        ]
    }

    pub fn screen(self, [x, z]: [i32; 2]) -> Point<Pixels> {
        self.bounds.center()
            + point(
                px(((f64::from(x) - self.center[0]) / self.scale) as f32),
                px(((f64::from(z) - self.center[1]) / self.scale) as f32),
            )
    }

    pub fn tile_bounds(self, key: Region) -> Bounds<Pixels> {
        let span = key.scale * TILE_SIZE;
        let snap =
            |p: Point<Pixels>| p.map(|v| px((f32::from(v) * self.density).round() / self.density));
        let a = snap(self.screen([key.x, key.z]));
        let b = snap(self.screen([key.x + span, key.z + span]));
        Bounds::new(a, size(b.x - a.x, b.y - a.y))
    }

    pub fn move_to(&mut self, center: [f64; 2]) {
        let limit = f64::from(WORLD_LIMIT);
        self.center = center.map(|v| v.clamp(-limit, limit));
    }

    pub fn zoom(&mut self, anchor: Point<Pixels>, factor: f64) {
        let [x, z] = self.world(anchor);
        let old = self.scale;
        self.scale = (old / factor).clamp(MIN_SCALE, MAX_SCALE);
        let ratio = self.scale / old;
        self.move_to([
            x + (self.center[0] - x) * ratio,
            z + (self.center[1] - z) * ratio,
        ]);
    }

    pub fn visible(self, padding: i32) -> Vec<Region> {
        let scale = self.level();
        let [left, top] = self.world(self.bounds.origin);
        let [right, bottom] = self.world(self.bounds.bottom_right());
        if right <= left || bottom <= top {
            return vec![];
        }
        let span = scale * TILE_SIZE;
        let range = |min: f64, max: f64| {
            let lo = ((min.floor() as i32).div_euclid(span) - padding)
                .max((-WORLD_LIMIT).div_euclid(span));
            let hi = (((max.ceil() as i32) - 1).div_euclid(span) + padding)
                .min(WORLD_LIMIT.div_euclid(span));
            lo..=hi
        };
        let mut cells = Vec::new();
        for col in range(left, right) {
            cells.extend(range(top, bottom).map(|row| Region {
                x: col * span,
                z: row * span,
                scale,
                preview: false,
            }));
        }
        cells.sort_by_cached_key(|key| {
            let dx = f64::from(key.x + span / 2) - self.center[0];
            let dz = f64::from(key.z + span / 2) - self.center[1];
            (dx * dx + dz * dz) as u64
        });
        cells
    }
}
impl Lab {
    pub(super) fn zoom(
        &mut self,
        anchor: Point<Pixels>,
        factor: f64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.drag.is_some() {
            return;
        }
        let scale = self
            .zoom_target
            .map_or(self.camera.scale, |(_, scale)| scale);
        let target = (scale / factor).clamp(MIN_SCALE, MAX_SCALE);
        if self.zoom_target.replace((anchor, target)).is_none() {
            self.zoom_frame(window, cx);
        }
    }

    fn zoom_frame(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((anchor, target)) = self.zoom_target else {
            return;
        };
        let ratio = self.camera.scale / target;
        let done = ratio.ln().abs() < 0.005;
        self.camera
            .zoom(anchor, if done { ratio } else { ratio.powf(0.36) });
        if done {
            self.zoom_target = None;
            self.sync_center(window, cx);
            self.refresh(cx);
            return;
        }
        let next = cx.listener(|lab, _, window, cx| lab.zoom_frame(window, cx));
        window.on_next_frame(move |window, cx| next(&(), window, cx));
        cx.notify();
    }

    pub(super) fn center_on(
        &mut self,
        at: [i32; 2],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.zoom_target = None;
        self.camera.move_to(at.map(f64::from));
        self.sync_center(window, cx);
        self.refresh(cx);
    }

    pub(super) fn sync_center(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let [east, south] = &self.coordinates;
        let [x, z] = self.camera.center.map(|n| n.round().to_string());
        east.update(cx, |field, cx| field.set_value(x, window, cx));
        south.update(cx, |field, cx| field.set_value(z, window, cx));
    }
}
