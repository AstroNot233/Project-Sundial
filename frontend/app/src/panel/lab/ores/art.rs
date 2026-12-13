// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Ore toggle images and pixel-art map textures, derived once from the bundled artwork.

use super::ores::{Art, ORES, OreDef};
use crate::panel::lab::{InvalidSlice, Lab, icons::render_image, items::Items};
use axlauncher_core::desktop::seed_map::ores::OreKind;
use axlauncher_ui::{AppContext, Context, RenderImage};
use image::{RgbaImage, imageops};
use std::{collections::HashMap, sync::Arc};

/// Toggle images are drawn at 24 px; this keeps them sharp at 2x density.
const BUTTON_SIDE: u32 = 48;
/// Map textures are pre-scaled with nearest sampling so blocks stay crisp.
const TEXTURE_SIDE: u32 = 64;
/// Candidate opacity, and the dimmer opacity of mined candidates.
const ORE_ALPHA: f32 = 0.78;
const MINED_ALPHA: f32 = 0.42;

/// Ore artwork keyed by kind; map textures also by deepslate variant and mined state.
#[derive(Default)]
pub(in crate::panel::lab) struct OreArt {
    buttons: HashMap<OreKind, Arc<RenderImage>>,
    textures: HashMap<(OreKind, bool, bool), Arc<RenderImage>>,
}

fn pixels(art: Art, items: &Items) -> Option<RgbaImage> {
    match art {
        Art::Bundled(bytes) => image::load_from_memory(bytes)
            .inspect_err(|error| tracing::warn!(%error, "Could not decode ore artwork"))
            .ok()
            .map(|image| image.into_rgba8()),
        Art::Item(id) => items.pixels(id).cloned(),
    }
}

fn button(source: &RgbaImage) -> Arc<RenderImage> {
    let filter = if source.width() > BUTTON_SIDE {
        imageops::FilterType::Lanczos3
    } else {
        imageops::FilterType::Nearest
    };
    render_image(imageops::resize(source, BUTTON_SIDE, BUTTON_SIDE, filter))
}

fn texture(source: &RgbaImage, alpha: f32) -> Arc<RenderImage> {
    let mut scaled = imageops::resize(
        source,
        TEXTURE_SIDE,
        TEXTURE_SIDE,
        imageops::FilterType::Nearest,
    );
    for pixel in scaled.pixels_mut() {
        pixel.0[3] = (f32::from(pixel.0[3]) * alpha) as u8;
    }
    render_image(scaled)
}

impl OreArt {
    pub fn build(items: &Items) -> Self {
        let mut art = Self::default();
        for ore in &ORES {
            art.add_ore(ore, items);
        }
        art
    }

    fn add_ore(&mut self, ore: &OreDef, items: &Items) {
        if let Some(source) = pixels(ore.image, items) {
            self.buttons.insert(ore.kind, button(&source));
        }
        let variants = [(false, Some(ore.texture)), (true, ore.deepslate)];
        let sources = variants
            .into_iter()
            .filter_map(|(deep, source)| Some((deep, pixels(source?, items)?)));
        for (deep, source) in sources {
            self.add_textures(ore.kind, deep, &source);
        }
    }

    fn add_textures(&mut self, kind: OreKind, deep: bool, source: &RgbaImage) {
        for (mined, alpha) in [(false, ORE_ALPHA), (true, MINED_ALPHA)] {
            self.textures
                .insert((kind, deep, mined), texture(source, alpha));
        }
    }

    pub fn button(&self, kind: OreKind) -> Option<Arc<RenderImage>> {
        self.buttons.get(&kind).cloned()
    }

    /// The deepslate texture below Y 0 when the ore has one.
    pub fn texture(&self, kind: OreKind, y: i32, mined: bool) -> Option<Arc<RenderImage>> {
        let deep = y < 0 && self.textures.contains_key(&(kind, true, mined));
        self.textures.get(&(kind, deep, mined)).cloned()
    }
}

impl Lab {
    /// Decodes the item atlas and the ore artwork off the UI thread once.
    pub(in crate::panel::lab) fn load_items(&mut self, cx: &mut Context<'_, Self>) {
        if self.items.read(cx).is_loaded() || self.items_loading {
            return;
        }
        self.items_loading = true;
        let job = cx.background_spawn(async move {
            let items = Items::load()?;
            let art = OreArt::build(&items);
            Ok::<_, crate::panel::lab::items::ItemsError>((items, art))
        });
        cx.spawn(async move |view, cx| {
            let loaded = job.await;
            let update = view.update(cx, |lab, cx| lab.items_loaded(loaded, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Seed map closed"));
        })
        .detach();
    }

    fn items_loaded(
        &mut self,
        loaded: Result<(Items, OreArt), crate::panel::lab::items::ItemsError>,
        cx: &mut Context<'_, Self>,
    ) {
        self.items_loading = false;
        match loaded {
            Ok((items, art)) => {
                self.items
                    .update(cx, |catalog, _| *catalog = Arc::new(items));
                self.ore_art = art;
            }
            Err(error) => self.error = Some(InvalidSlice::Engine(error.to_string())),
        }
        cx.notify();
    }
}
