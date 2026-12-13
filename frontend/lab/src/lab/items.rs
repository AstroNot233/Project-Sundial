// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Vanilla item artwork and names from the bundled 26.3 texture atlas and language files.

use axlauncher_ui::RenderImage;
use image::{RgbaImage, imageops};
use serde::Deserialize;
use std::{collections::HashMap, sync::Arc};

const ATLAS: &[u8] = include_bytes!("icons/items/texture-atlas.webp");
const LAYOUT: &[u8] = include_bytes!("icons/items/texture-atlas.json");
const MANIFEST: &[u8] = include_bytes!("icons/items/items.json");
const NAMES: &[u8] = include_bytes!("icons/items/names.json");

#[derive(Deserialize)]
struct Manifest {
    items: Vec<ManifestItem>,
}

#[derive(Deserialize)]
struct ManifestItem {
    id: String,
    readable: String,
    texture: String,
}

#[derive(Deserialize)]
struct Names {
    en_us: HashMap<String, String>,
    zh_cn: HashMap<String, String>,
}

/// Decoded item icons keyed by `minecraft:` id, plus their localized names.
#[derive(Default)]
pub(super) struct Items {
    art: HashMap<String, Arc<RenderImage>>,
    pixels: HashMap<String, RgbaImage>,
    readable: HashMap<String, String>,
    names: Option<Names>,
}

/// Errors from decoding the bundled atlas or its JSON indexes.
#[derive(Debug)]
pub(super) enum ItemsError {
    Image(image::ImageError),
    Json(serde_json::Error),
}

impl std::fmt::Display for ItemsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Image(error) => error.fmt(f),
            Self::Json(error) => error.fmt(f),
        }
    }
}

fn crop(atlas: &RgbaImage, [x, y, w, h]: [f64; 4]) -> Option<RgbaImage> {
    let [x, y, w, h] = [x, y, w, h].map(|v| v.max(0.).round() as u32);
    let fits = x + w <= atlas.width() && y + h <= atlas.height() && w > 0 && h > 0;
    fits.then(|| imageops::crop_imm(atlas, x, y, w, h).to_image())
}

impl Items {
    /// Blocking decode of the atlas and every item icon; run off the UI thread.
    pub fn load() -> Result<Self, ItemsError> {
        let atlas = image::load_from_memory(ATLAS)
            .map_err(ItemsError::Image)?
            .into_rgba8();
        let layout: HashMap<String, [f64; 4]> =
            serde_json::from_slice(LAYOUT).map_err(ItemsError::Json)?;
        let manifest: Manifest = serde_json::from_slice(MANIFEST).map_err(ItemsError::Json)?;
        let names: Names = serde_json::from_slice(NAMES).map_err(ItemsError::Json)?;
        let mut items = Self {
            names: Some(names),
            ..Self::default()
        };
        for item in manifest.items {
            let pixels = layout
                .get(&item.texture)
                .and_then(|rect| crop(&atlas, *rect));
            items.add(item, pixels);
        }
        Ok(items)
    }

    fn add(&mut self, item: ManifestItem, pixels: Option<RgbaImage>) {
        if let Some(pixels) = pixels {
            let art = super::icons::render_image(pixels.clone());
            self.art.insert(item.id.clone(), art);
            self.pixels.insert(item.id.clone(), pixels);
        }
        self.readable.insert(item.id, item.readable);
    }

    pub fn is_loaded(&self) -> bool {
        self.names.is_some()
    }

    pub fn icon(&self, id: &str) -> Option<Arc<RenderImage>> {
        self.art.get(&namespaced(id)).cloned()
    }

    /// The raw 32 px icon pixels, for callers that derive their own artwork.
    pub fn pixels(&self, id: &str) -> Option<&RgbaImage> {
        self.pixels.get(&namespaced(id))
    }

    /// The vanilla translation, falling back to English, the manifest name, then the id.
    pub fn name(&self, id: &str, language: &str) -> String {
        let id = namespaced(id);
        let path = id.trim_start_matches("minecraft:");
        let lookup = |key: &str| self.translate(key, language);
        lookup(&format!("block.minecraft.{path}"))
            .or_else(|| lookup(&format!("item.minecraft.{path}")))
            .or_else(|| self.readable.get(&id).cloned())
            .unwrap_or(id)
    }

    /// A translation key such as `enchantment.minecraft.sharpness`.
    pub fn translate(&self, key: &str, language: &str) -> Option<String> {
        let names = self.names.as_ref()?;
        let preferred = match language {
            "zh-CN" => &names.zh_cn,
            _ => &names.en_us,
        };
        preferred.get(key).or_else(|| names.en_us.get(key)).cloned()
    }
}

fn namespaced(id: &str) -> String {
    let id = id.trim().to_lowercase();
    if id.contains(':') {
        id
    } else {
        format!("minecraft:{id}")
    }
}
