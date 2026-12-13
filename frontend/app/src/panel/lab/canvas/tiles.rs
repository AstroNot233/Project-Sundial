// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Center-first tile streaming. Camera changes replace pending work, not the picture.

use super::{camera::Camera, highlight::Tint};
use axlauncher_core::desktop::{
    data::DataRoot,
    seed_map::{InvalidSlice, LANES, Marker, Region, Renderer, Tile, World},
};
use axlauncher_ui::{App, RenderImage};
use image::{Frame, Rgba, RgbaImage};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

const CACHE_LIMIT: usize = 64 * 1024 * 1024;

pub(super) struct Raster {
    pub image: Arc<RenderImage>,
    pub ids: Vec<u8>,
    base: RgbaImage,
    pub markers: Vec<Marker>,
    used: u64,
    stale: bool,
}

impl Raster {
    fn new(key: Region, tile: Tile) -> Self {
        let side = key.side() as u32;
        let mut pixels = RgbaImage::new(side, side);
        let mut ids = Vec::with_capacity(tile.pixels.len() / 4);
        for (pixel, &[r, g, b, id]) in pixels.pixels_mut().zip(tile.pixels.as_chunks::<4>().0) {
            *pixel = Rgba([b, g, r, 255]);
            ids.push(id);
        }
        Self {
            image: atlas_image(&pixels),
            ids,
            base: pixels,
            markers: tile.markers,
            used: 0,
            stale: false,
        }
    }

    fn bytes(&self) -> usize {
        self.ids.len() * 9 + self.markers.len() * size_of::<Marker>()
    }

    /// Replaces the displayed image and returns the old one for the GPU cache to drop.
    fn retint(&mut self, tint: Option<Tint>) -> Arc<RenderImage> {
        let image = match tint {
            Some(tint) => atlas_image(&tint.apply(&self.base, &self.ids)),
            None => atlas_image(&self.base),
        };
        std::mem::replace(&mut self.image, image)
    }
}

fn atlas_image(pixels: &RgbaImage) -> Arc<RenderImage> {
    // A duplicated texel border keeps linear filtering inside this atlas tile.
    Arc::new(RenderImage::new(vec![Frame::new(pad_edges(pixels))]))
}

pub(super) fn pad_edges(pixels: &RgbaImage) -> RgbaImage {
    let side = pixels.width();
    RgbaImage::from_fn(side + 2, side + 2, |x, y| {
        *pixels.get_pixel(x.clamp(1, side) - 1, y.clamp(1, side) - 1)
    })
}

#[derive(Default)]
pub(super) struct Tiles {
    cache: HashMap<Region, Raster>,
    queue: VecDeque<Region>,
    active: [Option<(World, Region)>; LANES],
    epoch: u64,
    visible: Vec<Region>,
    bytes: usize,
    tint: Option<Tint>,
}

impl Tiles {
    pub fn iter(&self) -> impl Iterator<Item = (&Region, &Raster)> {
        self.cache.iter()
    }
    pub fn get(&self, key: &Region) -> Option<&Raster> {
        self.cache.get(key)
    }

    pub fn next(&mut self, lane: usize, root: DataRoot, world: World) -> Option<Work> {
        if self.active[lane].is_some() {
            return None;
        }
        let key = self.queue.pop_front()?;
        self.active[lane] = Some((world, key));
        Some(Work {
            root,
            world,
            key,
            markers_only: self.cache.contains_key(&key),
        })
    }

    pub fn finish(&mut self, lane: usize) -> Option<(World, Region)> {
        self.active[lane].take()
    }

    pub fn clear(&mut self, cx: &mut App) {
        self.queue.clear();
        self.visible.clear();
        self.bytes = 0;
        for (_, tile) in self.cache.drain() {
            cx.drop_image(tile.image, None);
        }
    }

    pub fn set_tint(&mut self, tint: Option<Tint>, cx: &mut App) {
        if self.tint == tint {
            return;
        }
        self.tint = tint;
        for tile in self.cache.values_mut() {
            cx.drop_image(tile.retint(tint), None);
        }
    }

    /// The colours currently shown for a tile, before atlas padding.
    pub fn shown_pixels(&self, key: Region) -> Option<RgbaImage> {
        let tile = self.cache.get(&key)?;
        Some(match self.tint {
            Some(tint) => tint.apply(&tile.base, &tile.ids),
            None => tile.base.clone(),
        })
    }

    pub fn reset_markers(&mut self) {
        self.stop();
        for tile in self.cache.values_mut() {
            self.bytes -= tile.markers.len() * size_of::<Marker>();
            tile.stale = true;
            tile.markers.clear();
        }
    }

    pub fn loading(&self) -> bool {
        self.visible
            .iter()
            .any(|key| self.cache.get(key).is_none_or(|tile| tile.stale))
    }

    pub fn stop(&mut self) {
        self.queue.clear();
        self.visible.clear();
    }

    pub fn plan(&mut self, world: World, camera: Camera) {
        let visible = camera.visible(0);
        if visible == self.visible {
            return;
        }
        self.visible = visible;
        self.epoch += 1;
        self.queue.clear();
        let previews = self
            .visible
            .iter()
            .filter(|key| key.scale < 256 && !self.cache.contains_key(key))
            .map(|key| Region {
                preview: true,
                ..*key
            })
            .collect::<Vec<_>>();
        let mut plan = previews;
        plan.extend(&self.visible);
        plan.extend(
            camera
                .visible(1)
                .into_iter()
                .filter(|k| !self.visible.contains(k)),
        );
        for key in plan {
            self.schedule(world, key);
        }
    }

    fn schedule(&mut self, world: World, key: Region) {
        if let Some(tile) = self.cache.get_mut(&key)
            && !tile.stale
        {
            tile.used = self.epoch;
            return;
        }
        if !self.active.contains(&Some((world, key))) {
            self.queue.push_back(key);
        }
    }

    fn remove(&mut self, key: Region, cx: &mut App) {
        if let Some(tile) = self.cache.remove(&key) {
            self.bytes -= tile.bytes();
            cx.drop_image(tile.image, None);
        }
    }

    pub fn insert(&mut self, key: Region, mut tile: Raster, cx: &mut App) {
        if key.preview
            && self.cache.contains_key(&Region {
                preview: false,
                ..key
            })
        {
            return;
        }
        self.remove(
            Region {
                preview: true,
                ..key
            },
            cx,
        );
        self.remove(key, cx);
        if self.tint.is_some() {
            cx.drop_image(tile.retint(self.tint), None);
        }
        tile.used = self.epoch;
        self.bytes += tile.bytes();
        self.cache.insert(key, tile);
        while self.bytes > CACHE_LIMIT && self.evict(cx) {}
    }

    pub fn update_markers(&mut self, key: Region, markers: Vec<Marker>, cx: &mut App) -> bool {
        if let Some(tile) = self.cache.get_mut(&key) {
            self.bytes -= tile.bytes();
            tile.markers = markers;
            tile.stale = false;
            tile.used = self.epoch;
            self.bytes += tile.bytes();
        } else {
            self.queue.push_front(key);
            return false;
        }
        while self.bytes > CACHE_LIMIT && self.evict(cx) {}
        true
    }

    fn evict(&mut self, cx: &mut App) -> bool {
        let victim = self
            .cache
            .iter()
            .filter(|(key, _)| {
                !self
                    .active
                    .iter()
                    .flatten()
                    .any(|(_, active)| active == *key)
                    && !self.visible.contains(&Region {
                        preview: false,
                        ..**key
                    })
            })
            .min_by_key(|(_, t)| t.used);
        let Some((&key, _)) = victim else {
            return false;
        };
        self.remove(key, cx);
        true
    }

    pub fn sample(&self, world: [i32; 2], level: i32) -> Option<u8> {
        let span = level * axlauncher_core::desktop::seed_map::TILE_SIZE;
        let [x, z] = world.map(|v| v.div_euclid(span) * span);
        let key = Region {
            x,
            z,
            scale: level,
            preview: false,
        };
        let tile = self.cache.get(&key)?;
        let pixel = (world[1] - z) / level * key.side() + (world[0] - x) / level;
        tile.ids.get(pixel as usize).copied()
    }
}

pub(super) enum Update {
    Image(Raster),
    Markers(Vec<Marker>),
}

pub(super) struct Work {
    markers_only: bool,
    root: DataRoot,
    world: World,
    key: Region,
}

impl Work {
    pub(super) async fn run(
        self,
        lane: usize,
        renderer: Option<Renderer>,
    ) -> Result<(Renderer, Update), InvalidSlice> {
        let renderer = match renderer {
            Some(r) => r,
            None => Renderer::acquire(lane)?,
        };
        if self.markers_only {
            let markers = renderer.markers(&self.root, self.world, self.key).await?;
            return Ok((renderer, Update::Markers(markers)));
        }
        let tile = renderer.render(&self.root, self.world, self.key).await?;
        Ok((renderer, Update::Image(Raster::new(self.key, tile))))
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/frontend/app/src/panel/lab/canvas/tiles.rs"]
mod tests;
