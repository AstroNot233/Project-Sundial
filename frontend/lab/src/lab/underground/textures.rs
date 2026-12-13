// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Vanilla block textures for the X-ray view, chosen per block and face axis.

use axlauncher_core::desktop::seed_map::underground::{
    BEDROCK, DEEPSLATE, DEEPSLATE_ORE, LAVA, NETHERRACK, ORE_BASE, WATER,
};

pub(super) const SIDE: usize = 16;
/// One 16 × 16 texture as RGBA texels, row by row.
pub(super) type Texture = [[u8; 4]; SIDE * SIDE];

macro_rules! block {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!("../icons/blocks/", $name, ".png")).as_slice(),
        )
    };
}

/// Texture names in index order; `Textures::index` refers to these.
const SOURCES: [(&str, &[u8]); 27] = [
    block!("stone"),
    block!("deepslate"),
    block!("deepslate_top"),
    block!("netherrack"),
    block!("water_still"),
    block!("lava_still"),
    block!("bedrock"),
    block!("diamond_ore"),
    block!("iron_ore"),
    block!("copper_ore"),
    block!("gold_ore"),
    block!("redstone_ore"),
    block!("lapis_ore"),
    block!("coal_ore"),
    block!("ancient_debris_side"),
    block!("ancient_debris_top"),
    block!("emerald_ore"),
    block!("nether_quartz_ore"),
    block!("nether_gold_ore"),
    block!("deepslate_diamond_ore"),
    block!("deepslate_iron_ore"),
    block!("deepslate_copper_ore"),
    block!("deepslate_gold_ore"),
    block!("deepslate_redstone_ore"),
    block!("deepslate_lapis_ore"),
    block!("deepslate_coal_ore"),
    block!("deepslate_emerald_ore"),
];

/// Ore textures by engine ore kind for the 13 minerals the volume places.
const ORE_TEXTURES: [&str; 13] = [
    "diamond_ore",
    "iron_ore",
    "iron_ore",
    "copper_ore",
    "copper_ore",
    "gold_ore",
    "redstone_ore",
    "lapis_ore",
    "coal_ore",
    "ancient_debris_side",
    "emerald_ore",
    "nether_quartz_ore",
    "nether_gold_ore",
];
/// Water is a grey texture that the game tints blue.
const WATER_TINT: [f32; 3] = [0.08, 0.25, 0.7];

pub(super) struct Textures {
    textures: Vec<Texture>,
    /// Texture index per block id and face axis.
    lookup: Vec<[u8; 3]>,
}

/// Mid grey, drawn if a texture index is ever out of range.
const FALLBACK: Texture = [[128, 128, 128, 255]; SIDE * SIDE];

fn find(name: &str) -> usize {
    SOURCES
        .iter()
        .position(|(source, _)| *source == name)
        .unwrap_or(0)
}

fn decode(bytes: &[u8], tint: Option<[f32; 3]>) -> image::ImageResult<Texture> {
    let image = image::load_from_memory(bytes)?.into_rgba8();
    let image = image::imageops::resize(
        &image,
        SIDE as u32,
        SIDE as u32,
        image::imageops::FilterType::Nearest,
    );
    let mut texture = [[0; 4]; SIDE * SIDE];
    for (texel, pixel) in texture.iter_mut().zip(image.pixels()) {
        let [r, g, b, a] = pixel.0;
        *texel = match tint {
            Some([tr, tg, tb]) => [
                (f32::from(r) * tr) as u8,
                (f32::from(g) * tg) as u8,
                (f32::from(b) * tb) as u8,
                a,
            ],
            None => [r, g, b, a],
        };
    }
    Ok(texture)
}

impl Textures {
    /// Blocking decode of the bundled textures; run off the UI thread.
    pub fn load() -> image::ImageResult<Self> {
        let textures = SOURCES
            .iter()
            .map(|(name, bytes)| decode(bytes, (*name == "water_still").then_some(WATER_TINT)))
            .collect::<Result<_, _>>()?;
        let lookup = (0..=u8::MAX)
            .map(|block| {
                std::array::from_fn(|axis| u8::try_from(Self::index(block, axis)).unwrap_or(0))
            })
            .collect();
        Ok(Self { textures, lookup })
    }

    pub fn get(&self, index: usize) -> &Texture {
        self.textures.get(index).unwrap_or(&FALLBACK)
    }

    /// The texture index for `block` seen along `axis` (0 X, 1 Y, 2 Z).
    pub fn texture(&self, block: u8, axis: usize) -> u8 {
        self.lookup
            .get(usize::from(block))
            .and_then(|axes| axes.get(axis))
            .copied()
            .unwrap_or(0)
    }

    fn index(block: u8, axis: usize) -> usize {
        let top = axis == 1;
        match block {
            DEEPSLATE if top => find("deepslate_top"),
            DEEPSLATE => find("deepslate"),
            NETHERRACK => find("netherrack"),
            WATER => find("water_still"),
            LAVA => find("lava_still"),
            BEDROCK => find("bedrock"),
            id if id >= ORE_BASE => ore(id, top),
            _ => find("stone"),
        }
    }
}

fn ore(id: u8, top: bool) -> usize {
    let deep = id >= ORE_BASE + DEEPSLATE_ORE;
    let kind = usize::from(id - ORE_BASE - if deep { DEEPSLATE_ORE } else { 0 });
    let Some(&name) = ORE_TEXTURES.get(kind) else {
        return find("stone");
    };
    let name = if name == "ancient_debris_side" && top {
        "ancient_debris_top"
    } else {
        name
    };
    if deep {
        let deep_name = format!("deepslate_{name}");
        let index = SOURCES.iter().position(|(source, _)| *source == deep_name);
        return index.unwrap_or_else(|| find(name));
    }
    find(name)
}
