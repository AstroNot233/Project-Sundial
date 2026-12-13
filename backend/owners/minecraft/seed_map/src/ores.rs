// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Versioned ore candidates computed by the bundled xpple/cubiomes engine.

use super::{DataDir, Dimension, InvalidSlice, Renderer, World};
use serde::Deserialize;

/// Ore groups in the engine's table order; the discriminant is the engine kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OreKind {
    Diamond,
    Iron,
    IronVein,
    Copper,
    CopperVein,
    Gold,
    Redstone,
    Lapis,
    Coal,
    Netherite,
    Emerald,
    Quartz,
    NetherGold,
    Andesite,
    Diorite,
    Granite,
    Dirt,
    Gravel,
    Infested,
    Deepslate,
    Tuff,
    Clay,
    Blackstone,
    Magma,
    SoulSand,
}

impl OreKind {
    pub const ALL: [Self; 25] = [
        Self::Diamond,
        Self::Iron,
        Self::IronVein,
        Self::Copper,
        Self::CopperVein,
        Self::Gold,
        Self::Redstone,
        Self::Lapis,
        Self::Coal,
        Self::Netherite,
        Self::Emerald,
        Self::Quartz,
        Self::NetherGold,
        Self::Andesite,
        Self::Diorite,
        Self::Granite,
        Self::Dirt,
        Self::Gravel,
        Self::Infested,
        Self::Deepslate,
        Self::Tuff,
        Self::Clay,
        Self::Blackstone,
        Self::Magma,
        Self::SoulSand,
    ];

    pub fn from_index(index: u8) -> Option<Self> {
        Self::ALL.get(usize::from(index)).copied()
    }

    pub fn index(self) -> u8 {
        self as u8
    }
}

/// The first release with versioned ore configurations in the engine.
pub const ORE_MIN_VERSION: i32 = 11300;

/// Ore prediction needs Java 1.13 and generates only outside the End.
pub fn supports_ores(world: World) -> bool {
    world.version_code() >= ORE_MIN_VERSION && world.dimension() != Dimension::End
}

impl World {
    /// Worlds with the same seed, version, dimension and world type generate the same ores.
    pub fn same_ores(self, other: Self) -> bool {
        self.same_seed(other) && self.dimension == other.dimension && self.flags() == other.flags()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OreHit {
    pub kind: OreKind,
    pub at: [i32; 3],
}

/// Candidates of one chunk; `truncated` means a kind reached its result budget.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OreChunk {
    pub hits: Vec<OreHit>,
    pub truncated: bool,
}

#[derive(Deserialize)]
struct Native {
    hits: Vec<[i32; 4]>,
    truncated: bool,
}

/// The engine accepts chunk coordinates within the 30 million block border.
const CHUNK_LIMIT: i32 = 1_875_000;

impl Renderer {
    pub async fn ores(
        &self,
        root: &DataDir,
        world: World,
        [cx, cz]: [i32; 2],
        kinds: &[OreKind],
    ) -> Result<OreChunk, InvalidSlice> {
        if !supports_ores(world) || kinds.is_empty() {
            return Ok(OreChunk::default());
        }
        if cx.abs() > CHUNK_LIMIT || cz.abs() > CHUNK_LIMIT {
            return Err(InvalidSlice::Coordinates);
        }
        let mut command = world.command("ores");
        command["cx"] = cx.into();
        command["cz"] = cz.into();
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
        let native: Native = serde_json::from_value(reply)
            .map_err(|error| InvalidSlice::Engine(error.to_string()))?;
        let mut seen = std::collections::HashSet::new();
        let hits = native
            .hits
            .into_iter()
            .filter_map(|[kind, x, y, z]| {
                let kind = OreKind::from_index(u8::try_from(kind).ok()?)?;
                Some(OreHit {
                    kind,
                    at: [x, y, z],
                })
            })
            .filter(|hit| seen.insert(*hit))
            .collect();
        Ok(OreChunk {
            hits,
            truncated: native.truncated,
        })
    }
}
