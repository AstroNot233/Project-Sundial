// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Structure starts inside a block rectangle, found through marker-only map queries.

use super::{DataRoot, Feature, InvalidSlice, Layers, Marker, Region, Renderer, TILE_SIZE, World};

/// Every structure with loot stays readable at this scale, so one pass finds them all.
const DISCOVERY_SCALE: i32 = 4;

/// An inclusive block rectangle, as `[[min_x, min_z], [max_x, max_z]]`.
pub type Rect = [[i32; 2]; 2];

/// Regions of the discovery scale that cover `rect`.
pub fn discovery_regions([min, max]: Rect) -> Vec<Region> {
    let span = DISCOVERY_SCALE * TILE_SIZE;
    let cells =
        |low: i32, high: i32| (low.div_euclid(span)..=high.div_euclid(span)).map(move |c| c * span);
    cells(min[0], max[0])
        .flat_map(|x| {
            cells(min[1], max[1]).map(move |z| Region {
                x,
                z,
                scale: DISCOVERY_SCALE,
                preview: false,
            })
        })
        .collect()
}

pub fn contains([min, max]: Rect, [x, z]: [i32; 2]) -> bool {
    (min[0]..=max[0]).contains(&x) && (min[1]..=max[1]).contains(&z)
}

impl Renderer {
    /// Starts of `kinds` in one discovery region that fall inside `rect`.
    pub async fn structures_in(
        &self,
        root: &DataRoot,
        world: World,
        region: Region,
        rect: Rect,
        kinds: &[Feature],
    ) -> Result<Vec<Marker>, InvalidSlice> {
        let mut layers = Layers::default();
        for &kind in kinds {
            layers.set(kind, true);
        }
        let world = world.with_layers(layers);
        let markers = self.markers(root, world, region).await?;
        Ok(markers
            .into_iter()
            .filter(|marker| kinds.contains(&marker.kind) && contains(rect, marker.at))
            .collect())
    }
}
