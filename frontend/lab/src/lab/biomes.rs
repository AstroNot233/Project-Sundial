// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Java biome IDs, the original seed map palette, picker groups and artwork.

use axlauncher_core::desktop::seed_map::Dimension;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Category {
    Beach,
    Cave,
    Desert,
    Forest,
    Ice,
    Jungle,
    Mesa,
    Mountains,
    Mushroom,
    Ocean,
    Plains,
    River,
    Savanna,
    Swamp,
    Taiga,
    Nether,
    End,
}

impl Category {
    pub(super) const ALL: [Self; 17] = [
        Self::Beach,
        Self::Cave,
        Self::Desert,
        Self::Forest,
        Self::Ice,
        Self::Jungle,
        Self::Mesa,
        Self::Mountains,
        Self::Mushroom,
        Self::Ocean,
        Self::Plains,
        Self::River,
        Self::Savanna,
        Self::Swamp,
        Self::Taiga,
        Self::Nether,
        Self::End,
    ];

    pub(super) fn label_key(self) -> &'static str {
        match self {
            Self::Beach => "seed-map.biome-group.beach",
            Self::Cave => "seed-map.biome-group.cave",
            Self::Desert => "seed-map.biome-group.desert",
            Self::Forest => "seed-map.biome-group.forest",
            Self::Ice => "seed-map.biome-group.ice",
            Self::Jungle => "seed-map.biome-group.jungle",
            Self::Mesa => "seed-map.biome-group.mesa",
            Self::Mountains => "seed-map.biome-group.mountains",
            Self::Mushroom => "seed-map.biome-group.mushroom",
            Self::Ocean => "seed-map.biome-group.ocean",
            Self::Plains => "seed-map.biome-group.plains",
            Self::River => "seed-map.biome-group.river",
            Self::Savanna => "seed-map.biome-group.savanna",
            Self::Swamp => "seed-map.biome-group.swamp",
            Self::Taiga => "seed-map.biome-group.taiga",
            Self::Nether => "seed-map.biome-group.nether",
            Self::End => "seed-map.biome-group.end",
        }
    }

    pub(super) fn dimension(self) -> Dimension {
        match self {
            Self::Nether => Dimension::Nether,
            Self::End => Dimension::End,
            _ => Dimension::Overworld,
        }
    }
}

/// One picker entry: ID, map colour, label key, artwork and group.
#[derive(Clone, Copy)]
pub(super) struct Biome {
    pub id: u8,
    pub color: u32,
    pub key: &'static str,
    pub art: &'static [u8],
    pub category: Category,
}

macro_rules! biome {
    ($id:expr, $color:expr, $slug:literal, $category:ident) => {
        Biome {
            id: $id,
            color: $color,
            key: concat!("seed-map.biome.", $slug),
            art: include_bytes!(concat!("icons/biomes/", $slug, ".webp")),
            category: Category::$category,
        }
    };
}

pub(super) const BIOMES: &[Biome] = &[
    biome!(16, 0xFADE55, "beach", Beach),
    biome!(26, 0xFAF0C0, "snowy-beach", Beach),
    biome!(25, 0xA2A284, "stony-shore", Beach),
    biome!(183, 0x031F29, "deep-dark", Cave),
    biome!(174, 0x4E3012, "dripstone-caves", Cave),
    biome!(175, 0x283C00, "lush-caves", Cave),
    biome!(187, 0xC8D232, "sulfur-caves", Cave),
    biome!(2, 0xFA9418, "desert", Desert),
    biome!(27, 0x307444, "birch-forest", Forest),
    biome!(185, 0xFF91C8, "cherry-grove", Forest),
    biome!(29, 0x40511A, "dark-forest", Forest),
    biome!(132, 0x2D8E49, "flower-forest", Forest),
    biome!(4, 0x056621, "forest", Forest),
    biome!(178, 0x47726C, "grove", Forest),
    biome!(155, 0x589C6C, "old-growth-birch-forest", Forest),
    biome!(186, 0x696D95, "pale-garden", Forest),
    biome!(188, 0xEB9234, "dappled-forest", Forest),
    biome!(34, 0x5B7352, "windswept-forest", Forest),
    biome!(181, 0xB0B3CE, "frozen-peaks", Ice),
    biome!(11, 0xA0A0FF, "frozen-river", Ice),
    biome!(140, 0xB4DCDC, "ice-spikes", Ice),
    biome!(168, 0x849500, "bamboo-jungle", Jungle),
    biome!(21, 0x507B0A, "jungle", Jungle),
    biome!(23, 0x60930F, "sparse-jungle", Jungle),
    biome!(37, 0xD94515, "badlands", Mesa),
    biome!(165, 0xFF6D3D, "eroded-badlands", Mesa),
    biome!(38, 0xB09765, "wooded-badlands", Mesa),
    biome!(180, 0xDCDCC8, "jagged-peaks", Mountains),
    biome!(177, 0x60A445, "meadow", Mountains),
    biome!(179, 0xC4C4C4, "snowy-slopes", Mountains),
    biome!(182, 0x7B8F74, "stony-peaks", Mountains),
    biome!(131, 0x888888, "windswept-gravelly-hills", Mountains),
    biome!(3, 0x606060, "windswept-hills", Mountains),
    biome!(14, 0xFF00FF, "mushroom-fields", Mushroom),
    biome!(46, 0x202070, "cold-ocean", Ocean),
    biome!(49, 0x202038, "deep-cold-ocean", Ocean),
    biome!(50, 0x404090, "deep-frozen-ocean", Ocean),
    biome!(48, 0x000040, "deep-lukewarm-ocean", Ocean),
    biome!(24, 0x000030, "deep-ocean", Ocean),
    biome!(10, 0x7070D6, "frozen-ocean", Ocean),
    biome!(45, 0x000090, "lukewarm-ocean", Ocean),
    biome!(0, 0x000070, "ocean", Ocean),
    biome!(44, 0x0000AC, "warm-ocean", Ocean),
    biome!(1, 0x8DB360, "plains", Plains),
    biome!(12, 0xFFFFFF, "snowy-plains", Plains),
    biome!(129, 0xB5DB88, "sunflower-plains", Plains),
    biome!(7, 0x0000FF, "river", River),
    biome!(35, 0xBDB25F, "savanna", Savanna),
    biome!(36, 0xA79D64, "savanna-plateau", Savanna),
    biome!(163, 0xE5DA87, "windswept-savanna", Savanna),
    biome!(184, 0x2CCC8E, "mangrove-swamp", Swamp),
    biome!(6, 0x07F9B2, "swamp", Swamp),
    biome!(32, 0x596651, "old-growth-pine-taiga", Taiga),
    biome!(160, 0x818E79, "old-growth-spruce-taiga", Taiga),
    biome!(30, 0x31554A, "snowy-taiga", Taiga),
    biome!(5, 0x0B6A5F, "taiga", Taiga),
    biome!(8, 0x572526, "nether-wastes", Nether),
    biome!(170, 0x4D3A2E, "soul-sand-valley", Nether),
    biome!(171, 0x981A11, "crimson-forest", Nether),
    biome!(172, 0x49907B, "warped-forest", Nether),
    biome!(173, 0x645F63, "basalt-deltas", Nether),
    biome!(9, 0x8080FF, "the-end", End),
    biome!(40, 0x4B4BAB, "small-end-islands", End),
    biome!(41, 0xC9C959, "end-midlands", End),
    biome!(42, 0xB5B536, "end-highlands", End),
    biome!(43, 0x7070CC, "end-barrens", End),
];

pub(super) fn biome(id: u8) -> (u32, &'static str) {
    BIOMES
        .iter()
        .find(|entry| entry.id == id)
        .map(|entry| (entry.color, entry.key))
        .unwrap_or((0x808080, "seed-map.unknown"))
}

/// The biomes that generate in `dimension`.
pub(super) fn in_dimension(dimension: Dimension) -> impl Iterator<Item = &'static Biome> {
    BIOMES
        .iter()
        .filter(move |entry| entry.category.dimension() == dimension)
}
