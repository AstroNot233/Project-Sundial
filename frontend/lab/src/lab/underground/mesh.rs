// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Cavity-facing faces of a chunk volume, sorted into the original X-ray layers.

use axlauncher_core::desktop::seed_map::underground::{
    AIR, BEDROCK, LAVA, NETHERRACK, ORE_BASE, STONE, VOLUME_SIDE, Volume, WATER,
};

/// The six layers the view can hide, in the original toggle order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layer {
    Terrain,
    Surface,
    Bedrock,
    Water,
    Lava,
    Ores,
}

impl Layer {
    pub const ALL: [Self; 6] = [
        Self::Terrain,
        Self::Surface,
        Self::Bedrock,
        Self::Water,
        Self::Lava,
        Self::Ores,
    ];

    pub fn bit(self) -> u8 {
        1 << self as u8
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Terrain => "seed-map.underground-3d.terrain",
            Self::Surface => "seed-map.underground-3d.surface",
            Self::Bedrock => "seed-map.underground-3d.bedrock",
            Self::Water => "seed-map.underground-3d.water",
            Self::Lava => "seed-map.underground-3d.lava",
            Self::Ores => "seed-map.underground-3d.ores",
        }
    }

    /// Fluids blend over the opaque pass.
    pub fn translucent(self) -> bool {
        matches!(self, Self::Water | Self::Lava)
    }
}

/// Outward normals of the six faces: -X, +X, -Y, +Y, -Z, +Z.
pub(super) const NORMALS: [[i32; 3]; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];

/// One visible block face in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Face {
    pub at: [i32; 3],
    pub side: u8,
    pub block: u8,
    pub layer: Layer,
}

/// A chunk's faces and the best place to start flying from.
#[derive(Default)]
pub(super) struct Mesh {
    pub faces: Vec<Face>,
    /// An open spot two blocks tall nearest the focus height, in world coordinates.
    pub spawn: Option<[f64; 3]>,
}

/// The original meshes at most this many faces per chunk.
const FACE_LIMIT: usize = 150_000;
const EYE_HEIGHT: f64 = 1.6;

fn layer_of(block: u8) -> Option<Layer> {
    match block {
        AIR => None,
        WATER => Some(Layer::Water),
        LAVA => Some(Layer::Lava),
        BEDROCK => Some(Layer::Bedrock),
        id if id >= ORE_BASE => Some(Layer::Ores),
        _ => Some(Layer::Terrain),
    }
}

/// Whether `block`'s face toward `neighbour` is visible in its layer.
fn shows(layer: Layer, block: u8, neighbour: u8) -> bool {
    let open = neighbour == AIR;
    match layer {
        Layer::Terrain => open || neighbour == WATER || neighbour == LAVA,
        Layer::Bedrock => neighbour != BEDROCK,
        Layer::Water | Layer::Lava => {
            let other = if block == WATER { LAVA } else { WATER };
            open || neighbour == other
        }
        Layer::Ores => neighbour < ORE_BASE,
        Layer::Surface => true,
    }
}

struct Builder<'a> {
    volume: &'a Volume,
    nether: bool,
    focus: usize,
    mesh: Mesh,
    spawn_distance: f64,
}

impl Builder<'_> {
    fn world(&self, [x, y, z]: [usize; 3]) -> [i32; 3] {
        let [ox, oy, oz] = self.volume.origin;
        [ox + x as i32, oy + y as i32, oz + z as i32]
    }

    fn push(&mut self, at: [usize; 3], side: usize, block: u8, layer: Layer) {
        if self.mesh.faces.len() >= FACE_LIMIT {
            return;
        }
        let at = self.world(at);
        self.mesh.faces.push(Face {
            at,
            side: side as u8,
            block,
            layer,
        });
    }

    fn surface_at(&self, x: usize, z: usize) -> Option<usize> {
        self.volume
            .surface
            .get(x * VOLUME_SIDE + z)
            .copied()
            .flatten()
    }

    /// The surface block draws its sides only where the neighbouring top differs.
    fn surface(&mut self, x: usize, z: usize) {
        let Some(top) = self
            .surface_at(x, z)
            .filter(|&top| self.volume.at(x, top, z) != BEDROCK)
        else {
            return;
        };
        let block = if self.nether { NETHERRACK } else { STONE };
        let differs = |normal: &[i32; 3]| {
            let nx = x.wrapping_add_signed(normal[0] as isize);
            let nz = z.wrapping_add_signed(normal[2] as isize);
            normal[1] != 0 || self.surface_at(nx, nz) != Some(top)
        };
        let sides = NORMALS
            .iter()
            .enumerate()
            .filter(|(_, normal)| differs(normal));
        for side in sides.map(|(side, _)| side).collect::<Vec<_>>() {
            self.push([x, top, z], side, block, Layer::Surface);
        }
    }

    fn consider_spawn(&mut self, [x, y, z]: [usize; 3]) {
        let height = self.volume.height;
        let open = |dy: usize| self.volume.at(x, y + dy, z) == AIR;
        if y == 0 || y + 2 >= height || !open(1) || !open(2) {
            return;
        }
        let half = VOLUME_SIDE as f64 / 2.;
        let distance = (x as f64 - half).powi(2)
            + (y as f64 - self.focus as f64).powi(2)
            + (z as f64 - half).powi(2);
        if distance < self.spawn_distance {
            self.spawn_distance = distance;
            let [wx, wy, wz] = self.world([x, y, z]);
            self.mesh.spawn = Some([
                f64::from(wx) + 0.5,
                f64::from(wy) + EYE_HEIGHT,
                f64::from(wz) + 0.5,
            ]);
        }
    }

    fn block(&mut self, at: [usize; 3], top: Option<usize>) {
        let [x, y, z] = at;
        let block = self.volume.at(x, y, z);
        let Some(layer) = layer_of(block) else {
            self.consider_spawn(at);
            return;
        };
        if layer == Layer::Terrain && Some(y) == top {
            return;
        }
        let visible = NORMALS
            .iter()
            .enumerate()
            .filter(|(_, normal)| self.face_visible(at, **normal, layer, block) == Some(true));
        for side in visible.map(|(side, _)| side).collect::<Vec<_>>() {
            self.push(at, side, block, layer);
        }
    }

    /// `None` for faces on the volume's open border, which the neighbouring chunk owns.
    fn face_visible(
        &self,
        [x, y, z]: [usize; 3],
        normal: [i32; 3],
        layer: Layer,
        block: u8,
    ) -> Option<bool> {
        let ny = y as isize + normal[1] as isize;
        if ny < 0 || ny >= self.volume.height as isize {
            return Some(layer == Layer::Bedrock);
        }
        let nx = x as isize + normal[0] as isize;
        let nz = z as isize + normal[2] as isize;
        let side = VOLUME_SIDE as isize;
        if nx < 0 || nz < 0 || nx >= side || nz >= side {
            return None;
        }
        let neighbour = self.volume.at(nx as usize, ny as usize, nz as usize);
        Some(shows(layer, block, neighbour))
    }
}

/// Faces for the inner 16 × 16 columns; the halo only informs visibility.
pub(super) fn build(volume: &Volume, nether: bool, focus_y: i32) -> Mesh {
    let height = volume.height;
    let focus = usize::try_from(focus_y - volume.origin[1])
        .unwrap_or(0)
        .clamp(1, height.saturating_sub(3).max(1));
    let mut builder = Builder {
        volume,
        nether,
        focus,
        mesh: Mesh::default(),
        spawn_distance: f64::INFINITY,
    };
    let columns = (1..VOLUME_SIDE - 1).flat_map(|x| (1..VOLUME_SIDE - 1).map(move |z| (x, z)));
    for (x, z) in columns {
        builder.surface(x, z);
        let top = builder.surface_at(x, z);
        for y in 0..height {
            builder.block([x, y, z], top);
        }
    }
    builder.mesh
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/lab/src/lab/underground/mesh.rs"]
mod tests;
