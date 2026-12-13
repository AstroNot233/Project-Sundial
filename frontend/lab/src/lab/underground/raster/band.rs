// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The pixel stage: covered pixels, depth testing, texturing, shading and fog.

use super::super::textures::{SIDE, Texture, Textures};
use super::{BACKGROUND, FOG_DEPTH, Triangle, Vertex};

/// A triangle being drawn with its planes and texture.
struct Paint<'a> {
    triangle: &'a Triangle,
    setup: &'a Setup,
    texture: &'a Texture,
    write_depth: bool,
}

/// One horizontal strip of the image with its depth rows.
pub(super) struct Band<'a> {
    pub top: usize,
    pub far: f32,
    pub width: usize,
    pub color: &'a mut [u8],
    pub depth: &'a mut [f32],
}

/// Edge and attribute planes of a triangle, as `a * x + b * y + c`, normalized by its area.
struct Setup {
    edges: [[f32; 3]; 3],
    /// Reciprocal depth, then texture U and V over depth.
    planes: [[f32; 3]; 3],
}

impl Setup {
    fn new(triangle: &Triangle) -> Option<Self> {
        let [p0, p1, p2] = &triangle.corners;
        let area = (p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x);
        if area.abs() < 1e-6 {
            return None;
        }
        let plane = |from: &Vertex, to: &Vertex| {
            let (a, b) = (from.y - to.y, to.x - from.x);
            [a / area, b / area, (from.x * to.y - to.x * from.y) / area]
        };
        let edges = [plane(p1, p2), plane(p2, p0), plane(p0, p1)];
        let values = |pick: fn(&Vertex) -> f32| [pick(p0), pick(p1), pick(p2)];
        let planes = [
            attribute(&edges, values(|v| v.w)),
            attribute(&edges, values(|v| v.u)),
            attribute(&edges, values(|v| v.v)),
        ];
        Some(Self { edges, planes })
    }
}

/// An attribute's plane from the per-corner values and the barycentric edge planes.
fn attribute(edges: &[[f32; 3]; 3], values: [f32; 3]) -> [f32; 3] {
    let mut plane = [0.; 3];
    for (edge, value) in edges.iter().zip(values) {
        plane[0] += edge[0] * value;
        plane[1] += edge[1] * value;
        plane[2] += edge[2] * value;
    }
    plane
}

fn covered(setup: &Setup, x: f32, y: f32) -> bool {
    setup.edges.iter().all(|edge| at(*edge, x, y) >= 0.)
}

fn at(plane: [f32; 3], x: f32, y: f32) -> f32 {
    plane[0] * x + plane[1] * y + plane[2]
}

impl Band<'_> {
    fn rows(&self) -> usize {
        self.depth.len() / self.width
    }

    fn draw(&mut self, triangle: &Triangle, textures: &Textures, write_depth: bool) {
        let [p0, p1, p2] = &triangle.corners;
        let bottom = self.top + self.rows();
        let min_y = p0.y.min(p1.y).min(p2.y).floor().max(self.top as f32) as usize;
        let max_y = (p0.y.max(p1.y).max(p2.y).ceil().max(0.) as usize).min(bottom);
        let min_x = p0.x.min(p1.x).min(p2.x).floor().max(0.) as usize;
        let max_x = (p0.x.max(p1.x).max(p2.x).ceil().max(0.) as usize).min(self.width);
        if min_y >= max_y || min_x >= max_x {
            return;
        }
        let Some(setup) = Setup::new(triangle) else {
            return;
        };
        let texture = textures.get(usize::from(triangle.texture));
        let paint = Paint {
            triangle,
            setup: &setup,
            texture,
            write_depth,
        };
        for row in min_y..max_y {
            self.span(&paint, row, [min_x, max_x]);
        }
    }

    /// Walks one row and shades the pixels inside all three edges.
    fn span(&mut self, paint: &Paint<'_>, row: usize, [min_x, max_x]: [usize; 2]) {
        let y = row as f32 + 0.5;
        let start = (row - self.top) * self.width;
        let setup = paint.setup;
        let inside = (min_x..max_x).filter(|column| covered(setup, *column as f32 + 0.5, y));
        for column in inside {
            let planes = setup.planes.map(|plane| at(plane, column as f32 + 0.5, y));
            self.pixel(paint, start + column, planes);
        }
    }

    /// Shades one covered pixel when it is nearer than what the depth buffer holds.
    fn pixel(&mut self, paint: &Paint<'_>, index: usize, [depth, u, v]: [f32; 3]) {
        if depth <= self.depth[index] {
            return;
        }
        let texel = paint.texture[texel_index(u / depth, v / depth)];
        if texel[3] < 8 {
            return;
        }
        if paint.write_depth {
            self.depth[index] = depth;
        }
        self.shade(index, texel, paint.triangle, depth);
    }

    fn shade(&mut self, index: usize, texel: [u8; 4], triangle: &Triangle, depth: f32) {
        let fog = fog(1. / depth, self.far);
        let pixel = &mut self.color[index * 4..index * 4 + 4];
        for (channel, target) in [(2, 0), (1, 1), (0, 2)] {
            let lit = f32::from(texel[channel]) * triangle.shade;
            let fogged = lit + (f32::from(BACKGROUND[channel]) - lit) * fog;
            let blended =
                f32::from(pixel[target]) + (fogged - f32::from(pixel[target])) * triangle.alpha;
            pixel[target] = blended.clamp(0., 255.) as u8;
        }
        pixel[3] = 255;
    }
}

fn fog(depth: f32, far: f32) -> f32 {
    let near = (far - FOG_DEPTH).max(0.);
    ((depth - near) / (far - near).max(1.)).clamp(0., 1.)
}

fn texel_index(u: f32, v: f32) -> usize {
    let scale = SIDE as f32;
    let tx = ((u * scale) as isize).clamp(0, SIDE as isize - 1) as usize;
    let ty = ((v * scale) as isize).clamp(0, SIDE as isize - 1) as usize;
    ty * SIDE + tx
}

pub(super) fn paint_band(
    band: &mut Band<'_>,
    opaque: &[Triangle],
    clear: &[Triangle],
    textures: &Textures,
) {
    for triangle in opaque {
        band.draw(triangle, textures, true);
    }
    for triangle in clear {
        band.draw(triangle, textures, false);
    }
}
