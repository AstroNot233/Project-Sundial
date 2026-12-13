// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Full-height chunk volumes with ore candidates for the underground X-ray view.

use super::{
    DataDir, Dimension, InvalidSlice, Renderer, World,
    ores::{OreKind, supports_ores},
};
use serde::Deserialize;

/// Volumes carry a one-block halo so faces on the chunk border know their neighbours.
pub const VOLUME_SIDE: usize = 18;
/// Block ids in a volume; ores are `ORE_BASE + kind`, plus `DEEPSLATE_ORE` in deepslate.
pub const AIR: u8 = 0;
pub const STONE: u8 = 1;
pub const DEEPSLATE: u8 = 2;
pub const NETHERRACK: u8 = 3;
pub const WATER: u8 = 4;
pub const LAVA: u8 = 5;
pub const BEDROCK: u8 = 6;
pub const ORE_BASE: u8 = 16;
pub const DEEPSLATE_ORE: u8 = 64;
/// Per-kind candidate budget, as the original volume used.
const ORES_PER_KIND: usize = 16_384;
const CHUNK_LIMIT: i32 = 1_875_000;
const FIRST_VERSION: i32 = 11400;
const TALL_VERSION: i32 = 11800;

/// One chunk column with its halo, indexed `(x * 18 + z) * height + y`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    /// World position of the halo's corner block at the bottom of the world.
    pub origin: [i32; 3],
    pub height: usize,
    pub blocks: Vec<u8>,
    /// Local Y of the top solid block per column, if the column has a surface.
    pub surface: Vec<Option<usize>>,
    pub truncated: bool,
}

impl Volume {
    pub fn at(&self, x: usize, y: usize, z: usize) -> u8 {
        let index = (x * VOLUME_SIDE + z) * self.height + y;
        self.blocks.get(index).copied().unwrap_or(AIR)
    }
}

/// The underground view needs Java 1.14 and has nothing to show in the End.
pub fn supports_underground(world: World) -> bool {
    world.version_code() >= FIRST_VERSION && world.dimension() != Dimension::End
}

/// The world's build height, as `[min_y, max_y)`.
pub fn vertical_range(world: World) -> [i32; 2] {
    let tall = world.version_code() >= TALL_VERSION;
    match world.dimension() {
        Dimension::Nether => [0, 128],
        Dimension::Overworld if tall => [-64, 320],
        _ => [0, 256],
    }
}

fn kinds(dimension: Dimension, center: bool) -> Vec<OreKind> {
    let all: &[OreKind] = match dimension {
        Dimension::Nether => &[OreKind::Netherite, OreKind::Quartz, OreKind::NetherGold],
        _ => &[
            OreKind::Diamond,
            OreKind::Iron,
            OreKind::IronVein,
            OreKind::Copper,
            OreKind::CopperVein,
            OreKind::Gold,
            OreKind::Redstone,
            OreKind::Lapis,
            OreKind::Coal,
            OreKind::Emerald,
        ],
    };
    let veins = [OreKind::IronVein, OreKind::CopperVein];
    all.iter()
        .copied()
        .filter(|kind| center || !veins.contains(kind))
        .collect()
}

#[derive(Deserialize)]
struct Native {
    blocks: String,
    heights: Vec<i32>,
}

#[derive(Deserialize)]
struct NativeOres {
    hits: Vec<[i32; 4]>,
    truncated: bool,
}

fn decode_hex(text: &str) -> Result<Vec<u8>, InvalidSlice> {
    let digit = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[high, low]| Some(digit(high)? << 4 | digit(low)?))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| InvalidSlice::Engine("Invalid underground volume".into()))
}

fn rock(nether: bool, deep: bool) -> u8 {
    match (nether, deep) {
        (true, _) => NETHERRACK,
        (false, true) => DEEPSLATE,
        (false, false) => STONE,
    }
}

/// Stone becomes deepslate below Y 0 in tall worlds and netherrack in the Nether.
fn remap(volume: &mut Volume, world: World) {
    let nether = world.dimension() == Dimension::Nether;
    let deep_until = (world.version_code() >= TALL_VERSION).then(|| -volume.origin[1]);
    for column in volume.blocks.chunks_exact_mut(volume.height) {
        for (y, block) in column.iter_mut().enumerate().filter(|(_, b)| **b == STONE) {
            *block = rock(nether, deep_until.is_some_and(|limit| (y as i32) < limit));
        }
    }
}

impl Volume {
    fn place_all(&mut self, hits: &[[i32; 4]]) {
        for &[kind, x, y, z] in hits {
            self.place(u8::try_from(kind).unwrap_or(u8::MAX), [x, y, z]);
        }
    }

    /// Replaces host rock with the ore candidate, deepslate hosts keeping their variant.
    fn place(&mut self, kind: u8, [x, y, z]: [i32; 3]) {
        let local = [x - self.origin[0], y - self.origin[1], z - self.origin[2]];
        let side = VOLUME_SIDE as i32;
        if !(0..side).contains(&local[0]) || !(0..side).contains(&local[2]) {
            return;
        }
        let Ok(ly) = usize::try_from(local[1]) else {
            return;
        };
        if ly >= self.height {
            return;
        }
        let index = (local[0] as usize * VOLUME_SIDE + local[2] as usize) * self.height + ly;
        let Some(host) = self
            .blocks
            .get_mut(index)
            .filter(|host| (STONE..=NETHERRACK).contains(*host))
        else {
            return;
        };
        let deep = if *host == DEEPSLATE { DEEPSLATE_ORE } else { 0 };
        *host = ORE_BASE + kind + deep;
    }
}

impl Renderer {
    /// The chunk at block `[x, z]` (a multiple of 16) with ore candidates from it and its neighbours.
    pub async fn underground_chunk(
        &self,
        root: &DataDir,
        world: World,
        [x, z]: [i32; 2],
    ) -> Result<Volume, InvalidSlice> {
        if !supports_underground(world) || x % 16 != 0 || z % 16 != 0 {
            return Err(InvalidSlice::Coordinates);
        }
        let [min_y, max_y] = vertical_range(world);
        let height = usize::try_from(max_y - min_y).map_err(|_| InvalidSlice::Coordinates)?;
        let mut command = world.command("chunk");
        command["x"] = x.into();
        command["z"] = z.into();
        command["height"] = height.into();
        let reply = self
            .0
            .call(root, command)
            .await
            .map_err(InvalidSlice::Engine)?;
        let native: Native = serde_json::from_value(reply)
            .map_err(|error| InvalidSlice::Engine(error.to_string()))?;
        let blocks = decode_hex(&native.blocks)?;
        if blocks.len() != VOLUME_SIDE * VOLUME_SIDE * height {
            return Err(InvalidSlice::Engine(
                "Invalid underground volume size".into(),
            ));
        }
        let surface = native
            .heights
            .iter()
            .map(|&top| {
                usize::try_from(top - 1 - min_y)
                    .ok()
                    .filter(|_| top > min_y)
            })
            .collect();
        let mut volume = Volume {
            origin: [x - 1, min_y, z - 1],
            height,
            blocks,
            surface,
            truncated: false,
        };
        remap(&mut volume, world);
        if supports_ores(world) {
            self.place_ores(root, world, [x / 16, z / 16], &mut volume)
                .await?;
        }
        Ok(volume)
    }

    async fn place_ores(
        &self,
        root: &DataDir,
        world: World,
        [cx, cz]: [i32; 2],
        volume: &mut Volume,
    ) -> Result<(), InvalidSlice> {
        let neighbours = (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| [cx + dx, cz + dz]));
        let inside = neighbours.filter(|chunk| chunk.iter().all(|c| c.abs() <= CHUNK_LIMIT));
        for chunk in inside.collect::<Vec<_>>() {
            let kinds = kinds(world.dimension(), chunk == [cx, cz]);
            let mut command = world.command("ores");
            command["cx"] = chunk[0].into();
            command["cz"] = chunk[1].into();
            command["per_kind"] = ORES_PER_KIND.into();
            command["kinds"] = kinds
                .iter()
                .map(|kind| kind.index())
                .collect::<Vec<_>>()
                .into();
            let reply = self
                .0
                .call(root, command)
                .await
                .map_err(InvalidSlice::Engine)?;
            let native: NativeOres = serde_json::from_value(reply)
                .map_err(|error| InvalidSlice::Engine(error.to_string()))?;
            volume.truncated |= native.truncated;
            volume.place_all(&native.hits);
        }
        Ok(())
    }
}
