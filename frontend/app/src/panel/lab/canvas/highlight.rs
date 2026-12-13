// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Biome highlighting tints cached rasters from their biome IDs without a new render.

use axlauncher_core::desktop::seed_map::Dimension;
use image::{Rgba, RgbaImage};

/// Overworld colours outside the selection keep this share of their brightness.
const DARKEN: u16 = 77;
/// Nether and End colours outside the selection keep this share of their distance to white.
const LIGHTEN: u16 = 51;

/// A set of Java biome IDs with the tint rule of its dimension.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Tint {
    biomes: [u64; 4],
    lighten: bool,
}

impl Tint {
    pub fn new(biomes: impl IntoIterator<Item = u8>, dimension: Dimension) -> Option<Self> {
        let mut tint = Self {
            biomes: [0; 4],
            lighten: dimension != Dimension::Overworld,
        };
        for id in biomes {
            tint.insert(id);
        }
        (tint.biomes != [0; 4]).then_some(tint)
    }

    fn insert(&mut self, id: u8) {
        if let Some(word) = self.biomes.get_mut(usize::from(id / 64)) {
            *word |= 1 << (id % 64);
        }
    }

    pub fn contains(self, id: u8) -> bool {
        self.biomes
            .get(usize::from(id / 64))
            .is_some_and(|word| word & (1 << (id % 64)) != 0)
    }

    fn fade(self, channel: u8) -> u8 {
        let value = u16::from(channel);
        let faded = if self.lighten {
            255 - (((255 - value) * LIGHTEN) >> 8)
        } else {
            (value * DARKEN) >> 8
        };
        u8::try_from(faded).unwrap_or(u8::MAX)
    }

    /// Fades every pixel whose biome is outside the selection.
    pub fn apply(self, base: &RgbaImage, ids: &[u8]) -> RgbaImage {
        let mut image = base.clone();
        let faded = image
            .pixels_mut()
            .zip(ids)
            .filter(|(_, id)| !self.contains(**id));
        for (pixel, _) in faded {
            let Rgba([r, g, b, a]) = *pixel;
            *pixel = Rgba([self.fade(r), self.fade(g), self.fade(b), a]);
        }
        image
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/frontend/app/src/panel/lab/canvas/highlight.rs"]
mod tests;
