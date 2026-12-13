// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Java Edition seed map queries and interpretation of the worker's results.

mod assets;
pub mod discovery;
mod features;
pub mod ores;
pub mod profile;
pub mod structure;
pub mod underground;
mod versions;
pub mod world_import;
use axlauncher_storage::DataDir;
use axlauncher_worker::seed_map;
pub use features::{Feature, Layers};
pub use structure::{Block, Layout, Part};
use versions::VERSIONS;
use versions::version_code;
pub use versions::versions;

pub const TILE_SIZE: i32 = 256;
pub const LANES: usize = seed_map::LANES;
pub const WORLD_LIMIT: i32 = 30_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dimension {
    Overworld = 0,
    Nether = -1,
    End = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Marker {
    pub kind: Feature,
    pub at: [i32; 2],
    pub ship: Option<bool>,
}

impl Marker {
    fn decode([x, z, mask, ship]: [i32; 4]) -> Result<Self, InvalidSlice> {
        let kind = Feature::ALL
            .into_iter()
            .find(|k| *k as i32 == mask)
            .ok_or_else(|| InvalidSlice::Engine("Unknown marker kind".into()))?;
        Ok(Self {
            kind,
            at: [x, z],
            ship: (ship >= 0).then_some(ship == 1),
        })
    }
}

pub struct Tile {
    pub pixels: Vec<u8>,
    pub markers: Vec<Marker>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct World {
    seed: i64,
    version: i32,
    dimension: Dimension,
    pub elevation: i32,
    terrain: bool,
    contours: bool,
    layers: Layers,
    /// Java "Large Biomes" world type, available from 1.3.
    large_biomes: bool,
}

/// Large Biomes exists from Java 1.3.
const LARGE_BIOMES_MIN_CODE: i32 = 10300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Region {
    pub x: i32,
    pub z: i32,
    pub scale: i32,
    pub preview: bool,
}

impl Region {
    pub fn side(self) -> i32 {
        if self.preview {
            TILE_SIZE / 4
        } else {
            TILE_SIZE
        }
    }
    pub fn step(self) -> i32 {
        if self.preview {
            self.scale.saturating_mul(4)
        } else {
            self.scale
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum InvalidSlice {
    Seed,
    Coordinates,
    Version,
    Engine(String),
}

fn java_hash(seed: &str) -> i64 {
    let hash = seed.encode_utf16().fold(0_i32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(i32::from(unit))
    });
    i64::from(hash)
}

impl World {
    pub fn new(
        seed: &str,
        version: &str,
        dimension: Dimension,
        elevation: i32,
    ) -> Result<Self, InvalidSlice> {
        let seed = seed.trim();
        if seed.is_empty() {
            return Err(InvalidSlice::Seed);
        }
        let seed = seed.parse().unwrap_or_else(|_| java_hash(seed));
        let &(_, version) = VERSIONS
            .iter()
            .find(|(label, _)| *label == version)
            .ok_or(InvalidSlice::Version)?;
        if (dimension == Dimension::End && version < 10900)
            || (dimension == Dimension::Nether && version < 11600)
        {
            return Err(InvalidSlice::Version);
        }
        if !(-64..=319).contains(&elevation) {
            return Err(InvalidSlice::Coordinates);
        }
        Ok(Self {
            seed,
            version,
            dimension,
            elevation,
            terrain: true,
            contours: false,
            layers: Layers::default(),
            large_biomes: false,
        })
    }

    pub fn supports_large_biomes(version: &str) -> bool {
        version_code(version).is_some_and(|code| code >= LARGE_BIOMES_MIN_CODE)
    }

    pub fn with_terrain(self, terrain: bool, contours: bool) -> Self {
        Self {
            terrain,
            contours: terrain && contours,
            ..self
        }
    }

    pub fn with_large_biomes(self, large_biomes: bool) -> Self {
        Self {
            large_biomes,
            ..self
        }
    }

    pub fn with_layers(self, layers: Layers) -> Self {
        Self { layers, ..self }
    }

    pub fn same_map(self, other: Self) -> bool {
        self.with_layers(other.layers) == other
    }

    fn spawn_query(self) -> Self {
        Self {
            dimension: Dimension::Overworld,
            layers: Layers(Feature::Spawn as u32),
            ..self
        }
    }

    fn flags(self) -> i32 {
        i32::from(self.large_biomes && self.version >= LARGE_BIOMES_MIN_CODE)
    }

    pub fn version_code(self) -> i32 {
        self.version
    }

    /// The shared fields of every worker request for this world.
    fn command(self, op: &str) -> serde_json::Value {
        serde_json::json!({
            "op": op,
            "seed": (self.seed as u64).to_string(),
            "version": self.version,
            "dimension": self.dimension as i32,
            "flags": self.flags(),
        })
    }

    /// History groups generated worlds by seed and version.
    pub fn same_seed(self, other: Self) -> bool {
        self.seed == other.seed && self.version == other.version
    }

    /// The Overworld spawn depends on the seed, version and effective generator flags.
    pub fn same_spawn(self, other: Self) -> bool {
        self.same_seed(other) && self.flags() == other.flags()
    }

    pub fn dimension(self) -> Dimension {
        self.dimension
    }

    fn request(self, region: Region) -> Result<seed_map::Tile, InvalidSlice> {
        let limit = WORLD_LIMIT + TILE_SIZE * 256;
        let scale = region.step();
        if !matches!(region.scale, 1 | 4 | 16 | 64 | 256)
            || scale > 256
            || !(-limit..=limit).contains(&region.x)
            || !(-limit..=limit).contains(&region.z)
        {
            return Err(InvalidSlice::Coordinates);
        }
        Ok(seed_map::Tile {
            seed: (self.seed as u64).to_string(),
            flags: self.flags(),
            version: self.version,
            dimension: self.dimension as i32,
            markers_only: false,
            feature: if region.preview {
                0
            } else {
                self.layers.at_scale(region.scale).0
            },
            x: region.x.div_euclid(scale),
            z: region.z.div_euclid(scale),
            scale,
            width: region.side(),
            height: region.side(),
            elevation: self.elevation,
            terrain: self.terrain && !region.preview,
            contours: self.contours,
        })
    }
}

/// A batch holds a single native worker alive across adjacent tiles.
pub struct Renderer(seed_map::Renderer);

impl Renderer {
    pub fn acquire(lane: usize) -> Result<Self, InvalidSlice> {
        seed_map::Renderer::acquire(lane)
            .map(Self)
            .map_err(InvalidSlice::Engine)
    }

    /// Layer changes reuse the cached terrain and only query structure positions.
    pub async fn markers(
        &self,
        root: &DataDir,
        world: World,
        region: Region,
    ) -> Result<Vec<Marker>, InvalidSlice> {
        let mut query = world.request(region)?;
        if query.feature == 0 {
            return Ok(Vec::new());
        }
        query.markers_only = true;
        let (_, markers) = self
            .0
            .render(root, query)
            .await
            .map_err(InvalidSlice::Engine)?;
        markers.into_iter().map(Marker::decode).collect()
    }

    /// The Overworld spawn lies near the origin, so one coarse markers query finds it.
    pub async fn spawn(
        &self,
        root: &DataDir,
        world: World,
    ) -> Result<Option<[i32; 2]>, InvalidSlice> {
        let world = world.spawn_query();
        let span = Feature::Spawn.max_scale() * TILE_SIZE;
        let region = Region {
            x: -span / 2,
            z: -span / 2,
            scale: Feature::Spawn.max_scale(),
            preview: false,
        };
        let markers = self.markers(root, world, region).await?;
        Ok(markers
            .into_iter()
            .find(|marker| marker.kind == Feature::Spawn)
            .map(|marker| marker.at))
    }

    pub async fn render(
        &self,
        root: &DataDir,
        world: World,
        region: Region,
    ) -> Result<Tile, InvalidSlice> {
        let (pixels, markers) = self
            .0
            .render(root, world.request(region)?)
            .await
            .map_err(InvalidSlice::Engine)?;
        if pixels.len() != (region.side().pow(2) * 4) as usize {
            return Err(InvalidSlice::Engine("Invalid Cubiomes image size".into()));
        }
        let markers = markers
            .into_iter()
            .map(Marker::decode)
            .collect::<Result<_, _>>()?;
        Ok(Tile { pixels, markers })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/minecraft/seed_map/src/lib.rs"]
mod tests;
