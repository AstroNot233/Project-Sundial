// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Nearest-neighbour copies of magnified tiles. GPUI samples images bilinearly, so a
//! texel spanning many device pixels would blur; the original canvas drew them pixelated.

use super::{Lab, tiles::pad_edges};
use axlauncher_core::desktop::seed_map::Region;
use axlauncher_ui::{App, AppContext, Context, RenderImage};
use image::{Frame, RgbaImage, imageops::FilterType};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Upscale factors stop here; above it the residual blur is under a quarter texel.
const MAX_FACTOR: u32 = 8;

/// The nearest power-of-two upscale that keeps texel edges crisp at this magnification.
pub(super) fn factor(magnification: f64) -> u32 {
    let mut factor = 1;
    while factor < MAX_FACTOR && f64::from(factor) * 1.5 < magnification {
        factor *= 2;
    }
    factor
}

struct Copy {
    source: usize,
    image: Arc<RenderImage>,
}

#[derive(Default)]
pub(super) struct Sharp {
    copies: HashMap<(Region, u32), Copy>,
    pending: HashSet<(Region, u32, usize)>,
}

impl Sharp {
    pub fn get(
        &self,
        key: Region,
        factor: u32,
        source: &Arc<RenderImage>,
    ) -> Option<Arc<RenderImage>> {
        let copy = self.copies.get(&(key, factor))?;
        (copy.source == Arc::as_ptr(source) as usize).then(|| copy.image.clone())
    }

    fn retain(&mut self, wanted: &HashSet<(Region, u32)>, cx: &mut App) {
        let stale = self
            .copies
            .keys()
            .filter(|key| !wanted.contains(key))
            .copied()
            .collect::<Vec<_>>();
        let removed = stale.into_iter().filter_map(|key| self.copies.remove(&key));
        removed.for_each(|copy| cx.drop_image(copy.image, None));
    }
}

fn magnify(pixels: &RgbaImage, factor: u32) -> Arc<RenderImage> {
    let side = pixels.width() * factor;
    let large = image::imageops::resize(pixels, side, side, FilterType::Nearest);
    Arc::new(RenderImage::new(vec![Frame::new(pad_edges(&large))]))
}

impl Lab {
    fn on_screen(&self, key: Region) -> bool {
        self.camera.tile_bounds(key).intersects(&self.camera.bounds)
    }

    fn magnification(&self, key: Region) -> f64 {
        f64::from(key.scale) * f64::from(self.camera.density) / self.camera.scale
    }

    /// Builds missing crisp copies for visible tiles and drops copies no longer shown.
    pub(super) fn request_sharp(&mut self, cx: &mut Context<'_, Self>) {
        let level = self.camera.level();
        let visible = self
            .tiles
            .iter()
            .filter(|(key, _)| key.scale == level && !key.preview)
            .filter(|(key, _)| self.on_screen(**key))
            .map(|(key, tile)| (*key, Arc::as_ptr(&tile.image) as usize))
            .collect::<Vec<_>>();
        let mut wanted = HashSet::new();
        let magnified = visible
            .into_iter()
            .map(|(key, source)| (key, factor(self.magnification(key)), source))
            .filter(|&(_, factor, _)| factor > 1)
            .collect::<Vec<_>>();
        for (key, factor, source) in magnified {
            wanted.insert((key, factor));
            self.start_copy(key, factor, source, cx);
        }
        self.sharp.retain(&wanted, cx);
    }

    fn start_copy(&mut self, key: Region, factor: u32, source: usize, cx: &mut Context<'_, Self>) {
        let fresh = self
            .sharp
            .copies
            .get(&(key, factor))
            .is_some_and(|c| c.source == source);
        if fresh || !self.sharp.pending.insert((key, factor, source)) {
            return;
        }
        let Some(pixels) = self.tiles.shown_pixels(key) else {
            return;
        };
        let job = cx.background_spawn(async move { magnify(&pixels, factor) });
        let copy = (key, factor, source);
        cx.spawn(async move |view, cx| {
            let image = job.await;
            let update = view.update(cx, move |lab, cx| lab.finish_copy(copy, image, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Seed map closed"));
        })
        .detach();
    }

    fn finish_copy(
        &mut self,
        (key, factor, source): (Region, u32, usize),
        image: Arc<RenderImage>,
        cx: &mut Context<'_, Self>,
    ) {
        self.sharp.pending.remove(&(key, factor, source));
        let current = self
            .tiles
            .get(&key)
            .map(|tile| Arc::as_ptr(&tile.image) as usize);
        if current != Some(source) {
            cx.drop_image(image, None);
            return;
        }
        if let Some(old) = self
            .sharp
            .copies
            .insert((key, factor), Copy { source, image })
        {
            cx.drop_image(old.image, None);
        }
        cx.notify();
    }
}
#[cfg(test)]
#[path = "../../../../../../tests/frontend/app/src/panel/lab/canvas/sharp.rs"]
mod tests;
