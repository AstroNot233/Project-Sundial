// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Free flight: drag to look, WASD to move, Space and Shift to rise and sink, wheel for speed.

use super::Fly;
use axlauncher_core::desktop::seed_map::underground::{AIR, BEDROCK, LAVA, ORE_BASE, WATER};
use axlauncher_ui::{
    Context, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent, MouseDownEvent, MouseMoveEvent,
    ScrollEvent, Window,
};
use std::time::Instant;

pub(super) const DEFAULT_SPEED: f32 = 8.;
const MIN_SPEED: f32 = 4.;
const MAX_SPEED: f32 = 60.;
/// Each wheel notch scales the speed like the original walk view.
const SPEED_STEP: f32 = 0.85;
/// Radians turned per pixel of pointer travel.
const LOOK: f32 = 0.002;
const PITCH_LIMIT: f32 = 1.55;
/// The crosshair finds blocks up to this far away.
const REACH: f64 = 256.;
const MOVE_KEYS: [&str; 5] = ["w", "a", "s", "d", "space"];
const SHIFT: &str = "shift";
/// The ticker's frame interval while flying.
const FRAME: std::time::Duration = std::time::Duration::from_millis(16);

fn layer_bit(block: u8) -> u8 {
    use super::mesh::Layer;
    let layer = match block {
        WATER => Layer::Water,
        LAVA => Layer::Lava,
        BEDROCK => Layer::Bedrock,
        id if id >= ORE_BASE => Layer::Ores,
        _ => Layer::Terrain,
    };
    layer.bit()
}

impl Fly {
    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = event.keystroke.key.as_str();
        if key == "escape" {
            self.keys.clear();
            self.look = None;
            cx.notify();
            return;
        }
        if let Some(&key) = MOVE_KEYS.iter().find(|candidate| **candidate == key) {
            self.keys.insert(key);
            self.explored = true;
            self.tick = Some(Instant::now());
            self.start_ticker(cx);
            cx.stop_propagation();
        }
    }

    pub(super) fn key_up(
        &mut self,
        event: &KeyUpEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = event.keystroke.key.as_str();
        self.keys.retain(|held| *held != key);
        cx.notify();
    }

    pub(super) fn modifiers(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if event.modifiers.shift {
            self.keys.insert(SHIFT);
            self.tick = Some(Instant::now());
            self.start_ticker(cx);
        } else {
            self.keys.remove(SHIFT);
        }
        cx.notify();
    }

    pub(super) fn grab(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.look = Some(event.position);
        self.explored = true;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn turn(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(last) = self.look.filter(|_| event.pressed_button.is_some()) else {
            self.look = None;
            return;
        };
        let delta = event.position - last;
        self.camera.yaw -= f32::from(delta.x) * LOOK;
        self.camera.pitch =
            (self.camera.pitch - f32::from(delta.y) * LOOK).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        self.look = Some(event.position);
        self.dirty = true;
        cx.notify();
    }

    pub(super) fn release(&mut self, cx: &mut Context<'_, Self>) {
        self.look = None;
        cx.notify();
    }

    pub(super) fn wheel(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let delta = event.delta.pixel_delta(window.line_height()).y;
        let factor = if f32::from(delta) > 0. {
            1. / SPEED_STEP
        } else {
            SPEED_STEP
        };
        self.speed = (self.speed * factor).clamp(MIN_SPEED, MAX_SPEED).round();
        cx.stop_propagation();
        cx.notify();
    }

    /// Moves the camera for the time since the last frame; returns whether it moved.
    pub(super) fn step(&mut self) -> bool {
        let now = Instant::now();
        let elapsed = self
            .tick
            .map_or(0., |last| now.duration_since(last).as_secs_f32())
            .min(0.1);
        self.tick = Some(now);
        let held = |key: &str| f32::from(u8::from(self.keys.contains(key)));
        let forward = held("w") - held("s");
        let right = held("d") - held("a");
        let vertical = held("space") - held(SHIFT);
        if forward == 0. && right == 0. && vertical == 0. {
            return false;
        }
        let (sy, cy) = self.camera.yaw.sin_cos();
        let mut direction = [
            sy * forward - cy * right,
            vertical,
            cy * forward + sy * right,
        ];
        let length = direction
            .iter()
            .map(|v| v * v)
            .sum::<f32>()
            .sqrt()
            .max(f32::EPSILON);
        direction = direction.map(|v| v / length);
        for (axis, value) in self.camera.at.iter_mut().zip(direction) {
            *axis += f64::from(value * self.speed * elapsed);
        }
        self.dirty = true;
        true
    }

    /// Redraws about sixty times a second while a movement key is held.
    fn start_ticker(&mut self, cx: &mut Context<'_, Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |view, cx| Self::ticker(view, cx).await)
            .detach();
    }

    fn tick_frame(&mut self, cx: &mut Context<'_, Self>) -> bool {
        self.ticking = self.moving();
        cx.notify();
        self.ticking
    }

    pub(super) fn moving(&self) -> bool {
        !self.keys.is_empty()
    }

    fn block_at(&self, [x, y, z]: [i32; 3]) -> u8 {
        let origin = [x.div_euclid(16) * 16, z.div_euclid(16) * 16];
        let Some(chunk) = self.chunks.get(&origin) else {
            return AIR;
        };
        let volume = &chunk.volume;
        let local = |v: i32, o: i32| usize::try_from(v - o).ok();
        let (Some(lx), Some(ly), Some(lz)) = (
            local(x, volume.origin[0]),
            local(y, volume.origin[1]),
            local(z, volume.origin[2]),
        ) else {
            return AIR;
        };
        if ly >= volume.height {
            return AIR;
        }
        volume.at(lx, ly, lz)
    }

    fn visible_block(&self, cell: [i32; 3]) -> bool {
        let block = self.block_at(cell);
        block != AIR && self.layers & layer_bit(block) != 0
    }

    /// The first visible block along the view ray, stepping voxel by voxel.
    pub(super) fn target(&self) -> Option<[i32; 3]> {
        let origin = self.camera.at;
        let direction = self.camera.forward().map(f64::from);
        let mut cell = origin.map(|v| v.floor() as i32);
        let step = direction.map(|d| if d > 0. { 1 } else { -1 });
        let mut boundary: [f64; 3] =
            std::array::from_fn(|axis| first_boundary(origin[axis], cell[axis], direction[axis]));
        let delta = direction.map(inverse);
        let mut travelled = 0.;
        while travelled <= REACH && !self.visible_block(cell) {
            let axis = (0..3)
                .min_by(|a, b| boundary[*a].total_cmp(&boundary[*b]))
                .unwrap_or(0);
            travelled = boundary[axis];
            boundary[axis] += delta[axis];
            cell[axis] += step[axis];
        }
        (travelled <= REACH).then_some(cell)
    }
}

fn inverse(direction: f64) -> f64 {
    if direction == 0. {
        f64::INFINITY
    } else {
        (1. / direction).abs()
    }
}

/// Ray distance to the first cell border along one axis.
fn first_boundary(origin: f64, cell: i32, direction: f64) -> f64 {
    if direction == 0. {
        return f64::INFINITY;
    }
    let edge = f64::from(cell + i32::from(direction > 0.));
    (edge - origin) / direction
}

impl Fly {
    async fn ticker(view: axlauncher_ui::WeakEntity<Fly>, cx: &mut axlauncher_ui::AsyncApp) {
        let mut going = true;
        while going {
            cx.background_executor().timer(FRAME).await;
            going = view
                .update(cx, |fly, cx| fly.tick_frame(cx))
                .unwrap_or(false);
        }
    }
}
