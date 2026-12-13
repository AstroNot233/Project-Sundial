// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Orthographic projection with a depth buffer shared by the plan and orbit views.

use axlauncher_core::desktop::seed_map::Layout;
use axlauncher_ui::RenderImage;
use image::{Frame, Rgba, RgbaImage};
use std::sync::Arc;

/// The preview renders at this size, in the original's 4:3 frame.
pub(super) const WIDTH: u32 = 640;
pub(super) const HEIGHT: u32 = 480;
/// The frame size per screen axis, then a depth extent for the third.
const EXTENT: [u32; 3] = [WIDTH, HEIGHT, HEIGHT];
type Vec3 = [f32; 3];

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub plan: bool,
    pub cut: Option<i32>,
    pub focus: Option<usize>,
    /// World-space offset of the orbit pivot from the structure centre.
    pub pan: [f64; 3],
    /// Piece frames instead of the template blocks.
    pub frames: bool,
    /// Chest markers drawn through walls.
    pub chests: bool,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: 0.62,
            pitch: 0.53,
            zoom: 1.,
            plan: false,
            cut: None,
            focus: None,
            pan: [0.; 3],
            frames: false,
            chests: true,
        }
    }
}

struct Projection {
    axes: [Vec3; 3],
    center: [f64; 3],
    scale: f32,
}

impl Projection {
    fn new(layout: &Layout, orbit: Orbit) -> Self {
        let mut min = [i32::MAX; 3];
        let mut max = [i32::MIN; 3];
        for (_, part) in layout
            .parts
            .iter()
            .enumerate()
            .filter(|(i, _)| orbit.focus.is_none_or(|f| f == *i))
        {
            min = std::array::from_fn(|axis| min[axis].min(part.min[axis]));
            max = std::array::from_fn(|axis| max[axis].max(part.max[axis] + 1));
        }
        let center =
            std::array::from_fn(|i| (f64::from(min[i]) + f64::from(max[i])) / 2. + orbit.pan[i]);
        let [dx, dy, dz]: Vec3 = std::array::from_fn(|i| (max[i] - min[i]) as f32);
        let (s, c) = orbit.yaw.sin_cos();
        let (p, q) = orbit.pitch.sin_cos();
        let (axes, extent) = if orbit.plan {
            ([[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]], dx.max(dz))
        } else {
            (
                [[c, s * p, s * q], [0., -q, p], [-s, c * p, c * q]],
                dx.hypot(dz).hypot(dy),
            )
        };
        Self {
            axes,
            center,
            scale: HEIGHT as f32 * 0.91 * orbit.zoom / extent.max(1.),
        }
    }

    fn pan_delta(&self, delta: [f32; 2]) -> [f64; 3] {
        let scale = self.scale.max(f32::EPSILON);
        self.axes
            .map(|row| f64::from((row[0] * delta[0] + row[1] * delta[1]) / scale))
    }

    fn edges(&self, min: [i32; 3], max: [i32; 3]) -> [Vec3; 3] {
        std::array::from_fn(|axis| {
            self.axes[axis].map(|value| value * self.scale * (max[axis] + 1 - min[axis]) as f32)
        })
    }

    fn project(&self, at: [i32; 3]) -> Vec3 {
        let offset: Vec3 = std::array::from_fn(|i| (f64::from(at[i]) - self.center[i]) as f32);
        std::array::from_fn(|i| {
            EXTENT[i] as f32 / 2.
                + self.scale
                    * (self.axes[0][i] * offset[0]
                        + self.axes[1][i] * offset[1]
                        + self.axes[2][i] * offset[2])
        })
    }
}

/// Moves the pivot so the structure follows a drag of delta preview pixels.
/// Rotation and zoom then turn around the new view centre.
pub(super) fn panned(layout: &Layout, orbit: Orbit, delta: [f32; 2]) -> [f64; 3] {
    let projection = Projection::new(layout, orbit);
    let shift = projection.pan_delta(delta);
    std::array::from_fn(|axis| orbit.pan[axis] - shift[axis])
}

/// Chests draw over walls, as the original preview's X-ray markers.
const CHEST_HALF: u32 = 5;
const CHEST_FILL: [u8; 4] = [255, 189, 40, 255];
const CHEST_RIM: [u8; 4] = [15, 18, 20, 230];
/// A click selects the nearest chest within this many preview pixels.
const CHEST_REACH: f32 = 12.;

/// Containers without a known height sit at the middle of the structure.
fn chest_points(layout: &Layout, projection: &Projection) -> Vec<(u32, [f32; 2])> {
    let low = layout
        .parts
        .iter()
        .map(|part| part.min[1])
        .min()
        .unwrap_or_default();
    let high = layout
        .parts
        .iter()
        .map(|part| part.max[1])
        .max()
        .unwrap_or_default();
    layout
        .insight
        .containers()
        .map(|chest| {
            let at = [chest.x, chest.y.unwrap_or((low + high) / 2), chest.z];
            let [x, y, _] = projection.project(at);
            (chest.id, [x, y])
        })
        .collect()
}

/// The container under a preview pixel, if any.
pub(super) fn chest_at(layout: &Layout, orbit: Orbit, at: [f32; 2]) -> Option<u32> {
    let projection = Projection::new(layout, orbit);
    let distance = |[x, y]: [f32; 2]| (x - at[0]).hypot(y - at[1]);
    chest_points(layout, &projection)
        .into_iter()
        .filter(|(_, point)| distance(*point) <= CHEST_REACH)
        .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
        .map(|(id, _)| id)
}

fn paint_chest(pixels: &mut RgbaImage, [x, y]: [f32; 2]) {
    let (cx, cy) = (x.round() as i64, y.round() as i64);
    let half = i64::from(CHEST_HALF);
    let inside =
        |px: i64, py: i64| px >= 0 && py >= 0 && px < i64::from(WIDTH) && py < i64::from(HEIGHT);
    let cells = (cx - half..=cx + half)
        .flat_map(|px| (cy - half..=cy + half).map(move |py| (px, py)))
        .filter(|&(px, py)| inside(px, py));
    for (px, py) in cells {
        let rim = (px - cx).abs() == half || (py - cy).abs() == half;
        let color = if rim { CHEST_RIM } else { CHEST_FILL };
        pixels.put_pixel(px as u32, py as u32, Rgba(color));
    }
}

struct Surface {
    projection: Projection,
    pixels: RgbaImage,
    depth: Vec<f32>,
}

impl Surface {
    fn cuboid(&mut self, min: [i32; 3], max: [i32; 3], color: [u8; 3], outline: bool) {
        let origin = self.projection.project(min);
        let edges = self.projection.edges(min, max);
        for (normal, u, v, shade) in [(0, 1, 2, 0.76), (1, 2, 0, 1.), (2, 0, 1, 0.59)] {
            let dir = edges[normal];
            let start = face_origin(origin, dir);
            let ink = color.map(|c| (f32::from(c) * shade) as u8);
            face(self, start, edges[u], edges[v], ink, outline);
        }
    }
}
fn face_origin(origin: Vec3, dir: Vec3) -> Vec3 {
    if dir[2] > 0. {
        std::array::from_fn(|i| origin[i] + dir[i])
    } else {
        origin
    }
}
struct Scan {
    origin: Vec3,
    across: Vec3,
    down: Vec3,
    det: f32,
    edge: f32,
    ink: Rgba<u8>,
}
impl Scan {
    fn paint(&self, surface: &mut Surface, x: u32, y: u32, dy: f32) {
        let dx = x as f32 + 0.5 - self.origin[0];
        let along = (dx * self.down[1] - dy * self.down[0]) / self.det;
        let vertical = (dy * self.across[0] - dx * self.across[1]) / self.det;
        let distance = along.min(1. - along).min(vertical.min(1. - vertical));
        if distance < -0.0001 {
            return;
        }
        let z = self.origin[2] + self.across[2] * along + self.down[2] * vertical;
        let depth = &mut surface.depth[(y * WIDTH + x) as usize];
        if z < *depth {
            return;
        }
        *depth = z;
        let pixel = if distance < self.edge {
            Rgba([38, 30, 25, 255])
        } else {
            self.ink
        };
        surface.pixels.put_pixel(x, y, pixel);
    }
}
fn face(
    surface: &mut Surface,
    origin: Vec3,
    across: Vec3,
    down: Vec3,
    color: [u8; 3],
    outline: bool,
) {
    let det = across[0] * down[1] - down[0] * across[1];
    if det.abs() < 0.001 {
        return;
    }
    let range = |i: usize| {
        let a = origin[i] + across[i].min(0.) + down[i].min(0.);
        let b = origin[i] + across[i].max(0.) + down[i].max(0.);
        (a.floor() as u32)..(b.ceil() as u32).min(EXTENT[i])
    };
    let [red, green, blue] = color;
    let edge = if outline { 0.04 } else { 0. };
    for y in range(1) {
        let dy = y as f32 + 0.5 - origin[1];
        let row = Scan {
            origin,
            across,
            down,
            det,
            edge,
            ink: Rgba([blue, green, red, 255]),
        };
        for x in range(0) {
            row.paint(surface, x, y, dy);
        }
    }
}
pub(super) fn render(layout: &Layout, orbit: Orbit) -> Arc<RenderImage> {
    let mut surface = Surface {
        projection: Projection::new(layout, orbit),
        pixels: RgbaImage::new(WIDTH, HEIGHT),
        depth: vec![f32::NEG_INFINITY; (WIDTH * HEIGHT) as usize],
    };
    let cut = orbit.cut.unwrap_or(i32::MAX);
    for (i, part) in layout
        .parts
        .iter()
        .enumerate()
        .filter(|_| layout.blocks.is_empty() || orbit.frames)
    {
        if part.min[1] > cut || orbit.focus.is_some_and(|f| f != i) {
            continue;
        }
        let mut top = part.max;
        top[1] = top[1].min(cut);
        let color = if part.portal {
            [255, 162, 47]
        } else {
            [86, 156 + (i % 5) as u8 * 12, 210]
        };
        surface.cuboid(part.min, top, color, true);
    }
    let blocks = layout.blocks.iter().filter(|_| !orbit.frames);
    for block in blocks {
        if block.at[1] > cut || orbit.focus.is_some_and(|f| f != block.part) {
            continue;
        }
        surface.cuboid(block.at, block.at, block.color, false);
    }
    let chests = chest_points(layout, &surface.projection)
        .into_iter()
        .filter(|_| orbit.chests);
    for (_, point) in chests {
        paint_chest(&mut surface.pixels, point);
    }
    Arc::new(RenderImage::new(vec![Frame::new(surface.pixels)]))
}

#[cfg(test)]
#[path = "../../../../../../tests/frontend/app/src/panel/lab/details/projection.rs"]
mod tests;
