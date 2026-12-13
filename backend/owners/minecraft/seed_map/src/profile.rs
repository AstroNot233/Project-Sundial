// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! What the engine supports for one Java release, as the original version profiles.

use super::{DataDir, Dimension, InvalidSlice, Renderer, World};
use serde::Deserialize;

/// Engine capabilities of one release, indexed Overworld, Nether, End.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct VersionProfile {
    /// Feature bit masks that generate in each dimension.
    pub features: [u32; 3],
    /// Underground layers: bit 0 terrain, bit 1 caves, bit 2 canyons.
    pub underground: [u8; 3],
    pub biomes: Vec<u8>,
    /// Ore kinds, as indices into the original ore table.
    pub ores: Vec<u8>,
}

impl VersionProfile {
    pub fn dimension_index(dimension: Dimension) -> usize {
        match dimension {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::End => 2,
        }
    }
}

impl Renderer {
    pub async fn profile(
        &self,
        root: &DataDir,
        version: &str,
    ) -> Result<VersionProfile, InvalidSlice> {
        let world = World::new("0", version, Dimension::Overworld, 64)?;
        let reply = self
            .0
            .call(root, world.command("profile"))
            .await
            .map_err(InvalidSlice::Engine)?;
        serde_json::from_value(reply).map_err(|error| InvalidSlice::Engine(error.to_string()))
    }
}
