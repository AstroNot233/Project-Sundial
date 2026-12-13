// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! A banded, multithreaded rasterizer for textured block faces with a depth buffer.

mod band;
use super::mesh::{Face, Layer};
use super::textures::Textures;
use band::{Band, paint_band};
use std::sync::Arc;

/// Vertical field of view, as the original walk view.
const FOV_Y: f32 = 90. * std::f32::consts::PI / 180.;
const NEAR: f32 = 0.05;
/// Brightness per face direction, like Minecraft's flat block lighting.
const SHADE: [f32; 6] = [0.6, 0.6, 0.5, 1.0, 0.8, 0.8];
pub(super) const BACKGROUND: [u8; 3] = [18, 20, 24];
const WATER_ALPHA: f32 = 0.62;
const LAVA_ALPHA: f32 = 0.9;
/// Fog thickens over this many blocks before the view distance.
pub(super) const FOG_DEPTH: f32 = 32.;
/// Boxes this far outside the frustum still count as visible.
const CULL_SLACK: f32 = 2.;

/// Face corners in the original mesh order; texture V grows downwards.
const CORNERS: [[[i32; 3]; 4]; 6] = [
    [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
    [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]],
    [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
    [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]],
    [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]],
    [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
];
const UVS: [[f32; 2]; 4] = [[0., 1.], [1., 1.], [1., 0.], [0., 0.]];

/// Where the eye is and where it looks; yaw 0 faces +Z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Camera {
    pub at: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

impl Camera {
    pub fn forward(self) -> [f32; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [sy * cp, sp, cy * cp]
    }

    pub fn right(self) -> [f32; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        [-cy, 0., sy]
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Faces of one loaded chunk and their world-space bounds for culling.
pub(super) struct ChunkFaces {
    pub faces: Vec<Face>,
    pub textures: Vec<u8>,
    pub min: [i32; 3],
    pub max: [i32; 3],
}

/// What to draw: the camera, the viewport in pixels, the visible layers and the view distance.
#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub camera: Camera,
    pub width: usize,
    pub height: usize,
    pub layers: u8,
    pub distance: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Vertex {
    pub x: f32,
    pub y: f32,
    /// Reciprocal depth, and texture coordinates divided by depth.
    pub w: f32,
    pub u: f32,
    pub v: f32,
}

pub(super) struct Triangle {
    pub corners: [Vertex; 3],
    pub texture: u8,
    pub shade: f32,
    pub alpha: f32,
}

struct View {
    origin: [f64; 3],
    right: [f32; 3],
    up: [f32; 3],
    forward: [f32; 3],
    focal: f32,
    half: [f32; 2],
    distance: f32,
}

/// One of the eight corners of a box, picked by the bits of `index`.
fn box_corner(min: [i32; 3], max: [i32; 3], index: usize) -> [i32; 3] {
    std::array::from_fn(|axis| {
        if index >> axis & 1 == 1 {
            max[axis]
        } else {
            min[axis]
        }
    })
}

impl View {
    fn new(frame: Frame) -> Self {
        let forward = frame.camera.forward();
        let right = frame.camera.right();
        let half = [frame.width as f32 / 2., frame.height as f32 / 2.];
        Self {
            origin: frame.camera.at,
            right,
            up: cross(right, forward),
            forward,
            focal: half[1] / (FOV_Y / 2.).tan(),
            half,
            distance: frame.distance,
        }
    }

    /// Camera-space coordinates: right, up, forward.
    fn eye(&self, block: [i32; 3]) -> [f32; 3] {
        let rel: [f32; 3] =
            std::array::from_fn(|axis| (f64::from(block[axis]) - self.origin[axis]) as f32);
        [
            dot(rel, self.right),
            dot(rel, self.up),
            dot(rel, self.forward),
        ]
    }

    /// Whether any part of the box can be on screen and within the view distance.
    fn sees(&self, min: [i32; 3], max: [i32; 3]) -> bool {
        let corners = (0..8)
            .map(|index| self.eye(box_corner(min, max, index)))
            .collect::<Vec<_>>();
        let slope = [self.half[0] / self.focal, self.half[1] / self.focal];
        let all = |test: &dyn Fn(&[f32; 3]) -> bool| corners.iter().all(test);
        !(all(&|c| c[2] < NEAR)
            || all(&|c| c[2] > self.distance + FOG_DEPTH)
            || all(&|c| c[0] > c[2] * slope[0] + CULL_SLACK)
            || all(&|c| c[0] < -c[2] * slope[0] - CULL_SLACK)
            || all(&|c| c[1] > c[2] * slope[1] + CULL_SLACK)
            || all(&|c| c[1] < -c[2] * slope[1] - CULL_SLACK))
    }

    fn project(&self, point: [f32; 3], uv: [f32; 2]) -> Vertex {
        let inverse = 1. / point[2];
        Vertex {
            x: self.half[0] + point[0] * inverse * self.focal,
            y: self.half[1] - point[1] * inverse * self.focal,
            w: inverse,
            u: uv[0] * inverse,
            v: uv[1] * inverse,
        }
    }
}

type Corner = ([f32; 3], [f32; 2]);

/// The near-plane crossing between two corners.
fn crossing((a, ua): Corner, (b, ub): Corner) -> Corner {
    let t = (NEAR - a[2]) / (b[2] - a[2]);
    let lerp = |p: f32, q: f32| p + (q - p) * t;
    (
        [lerp(a[0], b[0]), lerp(a[1], b[1]), NEAR],
        [lerp(ua[0], ub[0]), lerp(ua[1], ub[1])],
    )
}

/// A clipped quad has at most five corners; this keeps them off the heap.
struct Polygon {
    corners: [Corner; 5],
    len: usize,
}

impl Polygon {
    fn push(&mut self, corner: Corner) {
        if let Some(slot) = self.corners.get_mut(self.len) {
            *slot = corner;
            self.len += 1;
        }
    }

    fn corners(&self) -> &[Corner] {
        &self.corners[..self.len]
    }
}

/// Clips a quad against the near plane, keeping texture coordinates.
fn clip(points: [Corner; 4]) -> Polygon {
    let mut out = Polygon {
        corners: [([0.; 3], [0.; 2]); 5],
        len: 0,
    };
    for index in 0..4 {
        let (from, to) = (points[index], points[(index + 1) % 4]);
        let (from_in, to_in) = (from.0[2] >= NEAR, to.0[2] >= NEAR);
        if from_in {
            out.push(from);
        }
        if from_in != to_in {
            out.push(crossing(from, to));
        }
    }
    out
}

/// Faces turned away from the eye are skipped, so cave walls show from either side of the rock.
fn faces_camera(face: &Face, eye: [f64; 3]) -> bool {
    let side = usize::from(face.side);
    let axis = side / 2;
    let positive = side % 2 == 1;
    let plane = f64::from(face.at[axis] + i32::from(positive));
    if positive {
        eye[axis] > plane
    } else {
        eye[axis] < plane
    }
}

fn alpha(layer: Layer) -> f32 {
    match layer {
        Layer::Water => WATER_ALPHA,
        Layer::Lava => LAVA_ALPHA,
        _ => 1.,
    }
}

fn face_triangles(view: &View, face: &Face, texture: u8, out: &mut Vec<Triangle>) {
    let side = usize::from(face.side);
    let [bx, by, bz] = face.at;
    let points: [Corner; 4] = std::array::from_fn(|i| {
        let [cx, cy, cz] = CORNERS[side][i];
        (view.eye([bx + cx, by + cy, bz + cz]), UVS[i])
    });
    if points
        .iter()
        .all(|(p, _)| p[2] < NEAR || p[2] > view.distance)
    {
        return;
    }
    let polygon = clip(points);
    let corners = polygon.corners();
    let Some(&(first, first_uv)) = corners.first() else {
        return;
    };
    let anchor = view.project(first, first_uv);
    for pair in corners.windows(2).skip(1) {
        let corners = [
            anchor,
            view.project(pair[0].0, pair[0].1),
            view.project(pair[1].0, pair[1].1),
        ];
        out.push(Triangle {
            corners,
            texture,
            shade: SHADE[side],
            alpha: alpha(face.layer),
        });
    }
}

/// Triangles of every visible face, opaque ones first.
fn triangles(
    view: &View,
    chunks: &[Arc<ChunkFaces>],
    layers: u8,
) -> (Vec<Triangle>, Vec<Triangle>) {
    let seen = chunks
        .iter()
        .filter(|chunk| view.sees(chunk.min, chunk.max))
        .collect::<Vec<_>>();
    let pass = |translucent: bool| {
        let mut out = Vec::new();
        let faces = seen
            .iter()
            .flat_map(|chunk| chunk.faces.iter().zip(&chunk.textures));
        let wanted = faces
            .filter(|(face, _)| faces_camera(face, view.origin))
            .filter(|(face, _)| {
                layers & face.layer.bit() != 0 && face.layer.translucent() == translucent
            });
        wanted.for_each(|(face, texture)| face_triangles(view, face, *texture, &mut out));
        out
    };
    (pass(false), pass(true))
}

/// Renders `chunks` from `frame.camera` into BGRA pixels.
pub(super) fn render(frame: Frame, chunks: &[Arc<ChunkFaces>], textures: &Textures) -> Vec<u8> {
    let view = View::new(frame);
    let (opaque, clear) = triangles(&view, chunks, frame.layers);
    let (width, height) = (frame.width.max(1), frame.height.max(1));
    let background = [BACKGROUND[2], BACKGROUND[1], BACKGROUND[0], 255];
    let mut color = background
        .iter()
        .copied()
        .cycle()
        .take(width * height * 4)
        .collect::<Vec<u8>>();
    let mut depth = vec![0_f32; width * height];
    let threads = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let rows = height.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let strips = color
            .chunks_mut(rows * width * 4)
            .zip(depth.chunks_mut(rows * width));
        for (index, (color, depth)) in strips.enumerate() {
            let mut band = Band {
                top: index * rows,
                far: frame.distance,
                width,
                color,
                depth,
            };
            let (opaque, clear) = (&opaque, &clear);
            scope.spawn(move || paint_band(&mut band, opaque, clear, textures));
        }
    });
    color
}

#[cfg(test)]
#[path = "../../../../../../tests/frontend/app/src/panel/lab/underground/raster.rs"]
mod tests;
