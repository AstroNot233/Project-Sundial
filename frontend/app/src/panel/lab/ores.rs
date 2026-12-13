// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The ore display mode: the original ore table, the scan cache and the visible candidates.

use axlauncher_core::desktop::seed_map::{Dimension, ores::OreKind};
use std::collections::BTreeSet;

/// Ores scan only when the map shows at most this many blocks per pixel.
pub(super) const ORE_MAX_SCALE: f64 = 0.25;
/// The Y range when no ore is selected.
const FULL_RANGE: [i32; 2] = [-64, 319];

/// A texture in the bundled ore set or a `minecraft:` item atlas id.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Art {
    Bundled(&'static [u8]),
    Item(&'static str),
}

/// One ore of the original table: home dimension, Y span and artwork.
pub(super) struct OreDef {
    pub kind: OreKind,
    pub dimension: Dimension,
    pub y: [i32; 2],
    pub band_rows: u32,
    pub image: Art,
    pub texture: Art,
    pub deepslate: Option<Art>,
}

/// Paths are relative to this file and include their folders.
macro_rules! bundled {
    ($path:literal) => {
        Art::Bundled(include_bytes!($path))
    };
}

const fn overworld(
    kind: OreKind,
    y: [i32; 2],
    band_rows: u32,
    image: Art,
    texture: Art,
    deepslate: Option<Art>,
) -> OreDef {
    OreDef {
        kind,
        dimension: Dimension::Overworld,
        y,
        band_rows,
        image,
        texture,
        deepslate,
    }
}

const fn block(kind: OreKind, dimension: Dimension, id: &'static str) -> OreDef {
    let nether = matches!(dimension, Dimension::Nether);
    OreDef {
        kind,
        dimension,
        y: if nether { [0, 127] } else { FULL_RANGE },
        band_rows: if nether { 128 } else { 384 },
        image: Art::Item(id),
        texture: Art::Item(id),
        deepslate: None,
    }
}

/// The original ore table in its display order.
pub(super) const ORES: [OreDef; 25] = [
    overworld(
        OreKind::Diamond,
        [-144, 16],
        160,
        bundled!("icons/ores/diamond-ore.png"),
        bundled!("icons/ores/flat/diamond_ore.png"),
        Some(bundled!("icons/ores/flat/deepslate_diamond_ore.png")),
    ),
    overworld(
        OreKind::Iron,
        [-64, 319],
        384,
        bundled!("icons/ores/iron-ore.png"),
        bundled!("icons/ores/flat/iron_ore.png"),
        Some(bundled!("icons/ores/flat/deepslate_iron_ore.png")),
    ),
    overworld(
        OreKind::IronVein,
        [-60, -8],
        128,
        bundled!("icons/ores/block-of-raw-iron.png"),
        bundled!("icons/ores/flat/iron_ore.png"),
        Some(bundled!("icons/ores/flat/deepslate_iron_ore.png")),
    ),
    overworld(
        OreKind::Copper,
        [-16, 112],
        144,
        bundled!("icons/ores/copper-ore.png"),
        bundled!("icons/ores/flat/copper_ore.png"),
        Some(bundled!("icons/ores/flat/deepslate_copper_ore.png")),
    ),
    overworld(
        OreKind::CopperVein,
        [0, 50],
        128,
        bundled!("icons/ores/block-of-raw-copper.png"),
        bundled!("icons/ores/flat/copper_ore.png"),
        Some(bundled!("icons/ores/flat/deepslate_copper_ore.png")),
    ),
    overworld(
        OreKind::Gold,
        [-64, 32],
        104,
        bundled!("icons/ores/gold-ore.png"),
        bundled!("icons/ores/flat/gold_ore.png"),
        Some(bundled!("icons/ores/flat/deepslate_gold_ore.png")),
    ),
    overworld(
        OreKind::Redstone,
        [-96, 15],
        112,
        bundled!("icons/ores/redstone-ore.png"),
        bundled!("icons/ores/flat/redstone_ore.png"),
        Some(bundled!("icons/ores/flat/deepslate_redstone_ore.png")),
    ),
    overworld(
        OreKind::Lapis,
        [-64, 64],
        136,
        bundled!("icons/ores/lapis-lazuli-ore.png"),
        bundled!("icons/ores/flat/lapis_ore.png"),
        Some(bundled!("icons/ores/flat/deepslate_lapis_ore.png")),
    ),
    overworld(
        OreKind::Coal,
        [0, 319],
        328,
        bundled!("icons/ores/coal-ore.png"),
        bundled!("icons/ores/flat/coal_ore.png"),
        Some(bundled!("icons/ores/flat/deepslate_coal_ore.png")),
    ),
    OreDef {
        kind: OreKind::Netherite,
        dimension: Dimension::Nether,
        y: [8, 119],
        band_rows: 128,
        image: bundled!("icons/ores/ancient-debris.png"),
        texture: bundled!("icons/ores/flat/ancient_debris_side.png"),
        deepslate: None,
    },
    block(
        OreKind::Emerald,
        Dimension::Overworld,
        "minecraft:emerald_ore",
    ),
    block(
        OreKind::Quartz,
        Dimension::Nether,
        "minecraft:nether_quartz_ore",
    ),
    block(
        OreKind::NetherGold,
        Dimension::Nether,
        "minecraft:nether_gold_ore",
    ),
    block(
        OreKind::Andesite,
        Dimension::Overworld,
        "minecraft:andesite",
    ),
    block(OreKind::Diorite, Dimension::Overworld, "minecraft:diorite"),
    block(OreKind::Granite, Dimension::Overworld, "minecraft:granite"),
    block(OreKind::Dirt, Dimension::Overworld, "minecraft:dirt"),
    block(OreKind::Gravel, Dimension::Overworld, "minecraft:gravel"),
    block(
        OreKind::Infested,
        Dimension::Overworld,
        "minecraft:infested_stone",
    ),
    block(
        OreKind::Deepslate,
        Dimension::Overworld,
        "minecraft:deepslate",
    ),
    block(OreKind::Tuff, Dimension::Overworld, "minecraft:tuff"),
    block(OreKind::Clay, Dimension::Overworld, "minecraft:clay"),
    block(
        OreKind::Blackstone,
        Dimension::Nether,
        "minecraft:blackstone",
    ),
    block(OreKind::Magma, Dimension::Nether, "minecraft:magma_block"),
    block(OreKind::SoulSand, Dimension::Nether, "minecraft:soul_sand"),
];

pub(super) fn definition(kind: OreKind) -> &'static OreDef {
    ORES.iter().find(|ore| ore.kind == kind).unwrap_or(&ORES[0])
}

pub(super) fn label_key(kind: OreKind) -> &'static str {
    match kind {
        OreKind::Diamond => "seed-map.ore.diamond",
        OreKind::Iron => "seed-map.ore.iron",
        OreKind::IronVein => "seed-map.ore.iron-vein",
        OreKind::Copper => "seed-map.ore.copper",
        OreKind::CopperVein => "seed-map.ore.copper-vein",
        OreKind::Gold => "seed-map.ore.gold",
        OreKind::Redstone => "seed-map.ore.redstone",
        OreKind::Lapis => "seed-map.ore.lapis",
        OreKind::Coal => "seed-map.ore.coal",
        OreKind::Netherite => "seed-map.ore.netherite",
        OreKind::Emerald => "seed-map.ore.emerald",
        OreKind::Quartz => "seed-map.ore.quartz",
        OreKind::NetherGold => "seed-map.ore.nether_gold",
        OreKind::Andesite => "seed-map.ore.andesite",
        OreKind::Diorite => "seed-map.ore.diorite",
        OreKind::Granite => "seed-map.ore.granite",
        OreKind::Dirt => "seed-map.ore.dirt",
        OreKind::Gravel => "seed-map.ore.gravel",
        OreKind::Infested => "seed-map.ore.infested",
        OreKind::Deepslate => "seed-map.ore.deepslate",
        OreKind::Tuff => "seed-map.ore.tuff",
        OreKind::Clay => "seed-map.ore.clay",
        OreKind::Blackstone => "seed-map.ore.blackstone",
        OreKind::Magma => "seed-map.ore.magma",
        OreKind::SoulSand => "seed-map.ore.soul_sand",
    }
}

/// Wide bands are expensive, so the per-pass chunk budget shrinks with the tallest band.
pub(super) fn scan_budget(kinds: &BTreeSet<OreKind>) -> usize {
    let rows = kinds
        .iter()
        .map(|&kind| definition(kind).band_rows)
        .max()
        .unwrap_or(1)
        .max(1);
    (33_600. / f64::from(rows)).round().max(60.) as usize
}

pub(super) fn y_range(kinds: &BTreeSet<OreKind>) -> [i32; 2] {
    let spans = kinds.iter().map(|&kind| definition(kind).y);
    spans
        .reduce(|[a, b], [c, d]| [a.min(c), b.max(d)])
        .unwrap_or(FULL_RANGE)
}

/// A candidate ore block, kept once per kind and column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Hit {
    pub kind: OreKind,
    pub at: [i32; 3],
}

impl Hit {
    pub fn key(self) -> [i32; 4] {
        let [x, y, z] = self.at;
        [i32::from(self.kind.index()), x, y, z]
    }
}

#[derive(Default)]
pub(super) struct OreFilter {
    selected: BTreeSet<OreKind>,
    y_min: Option<i32>,
    y_max: Option<i32>,
}

impl OreFilter {
    pub(super) fn with_default() -> Self {
        Self {
            selected: BTreeSet::from([OreKind::Diamond]),
            ..Self::default()
        }
    }

    /// The selection limited to ores that generate in `dimension`.
    pub(super) fn active(&self, available: &[OreKind]) -> BTreeSet<OreKind> {
        self.selected
            .iter()
            .copied()
            .filter(|kind| available.contains(kind))
            .collect()
    }

    pub(super) fn y_bounds(&self, available: &[OreKind]) -> [i32; 2] {
        let [low, high] = y_range(&self.active(available));
        let min = self.y_min.unwrap_or(low).clamp(low, high);
        let max = self.y_max.unwrap_or(high).clamp(min, high);
        [min, max]
    }

    pub(super) fn reset_range(&mut self) {
        self.y_min = None;
        self.y_max = None;
    }

    pub(super) fn includes(&self, kind: OreKind) -> bool {
        self.selected.contains(&kind)
    }

    pub(super) fn ensure_selection(&mut self, available: &[OreKind]) {
        if self.active(available).is_empty()
            && let Some(&first) = available.first()
        {
            self.selected.insert(first);
        }
    }

    pub(super) fn bulk(&mut self, action: u8, available: Vec<OreKind>) {
        match action {
            0 => self.selected.extend(available),
            1 => self.selected.retain(|kind| !available.contains(kind)),
            _ => {
                self.selected = Self::with_default().selected;
                self.ensure_selection(&available);
            }
        }
    }

    pub(super) fn set_bound(&mut self, lower: bool, value: i32, [low, high]: [i32; 2]) {
        if lower {
            self.y_min = Some(value.min(high));
        } else {
            self.y_max = Some(value.max(low));
        }
    }

    pub(super) fn toggle(&mut self, kind: OreKind) {
        if !self.selected.remove(&kind) {
            self.selected.insert(kind);
        }
    }
}
