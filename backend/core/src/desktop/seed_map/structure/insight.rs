// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! What the details panel shows besides geometry: variant, pieces, containers and limits.

use super::native::{Capabilities, Chest, FixedItem, Native, Pack, Piece, Position, Variant};
use crate::desktop::seed_map::Feature;
use serde::Serialize;

/// Ancient cities are capped like the original, which refused larger container lists.
const CITY_CONTAINER_LIMIT: usize = 8192;
/// The limit reported when any container uses an estimated loot seed.
const LOOT_SEED_ESTIMATED: &str = "loot_seed_estimated";

/// Structure facts beyond the layout, as the original details panel listed them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Insight {
    pub supported: bool,
    pub truncated: bool,
    variant: Option<Variant>,
    pub capabilities: Capabilities,
    pieces: Vec<PieceInfo>,
    containers: Vec<Container>,
    pub limits: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PieceInfo {
    pub id: usize,
    pub name: String,
    pub rotation: i32,
    /// `None` when the engine knows the piece but not where it sits.
    pub position: Option<Position>,
    pub eyes: Option<u8>,
    /// Whether the engine reported a footprint the 2D map can project.
    pub bounded: bool,
}

/// A chest or barrel; `estimated` loot uses a derived seed rather than the game's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    pub id: u32,
    pub piece: usize,
    pub x: i32,
    pub y: Option<i32>,
    pub z: i32,
    pub table: Option<String>,
    pub estimated: bool,
    #[serde(rename = "fixedItems")]
    pub fixed: Vec<FixedItem>,
}

impl From<&Piece> for PieceInfo {
    fn from(piece: &Piece) -> Self {
        Self {
            id: piece.id,
            name: piece.name.clone(),
            rotation: piece.rotation,
            position: (piece.position_known != Some(false)).then(|| piece.position.xyz()),
            eyes: piece.portal_eyes,
            bounded: piece.position_known != Some(false)
                && piece.min.is_some()
                && piece.max.is_some(),
        }
    }
}

impl From<&Chest> for Container {
    fn from(chest: &Chest) -> Self {
        Self {
            id: chest.id,
            piece: chest.piece,
            x: chest.x,
            y: None,
            z: chest.z,
            table: chest.table.clone(),
            estimated: false,
            fixed: Vec::new(),
        }
    }
}

fn rotate_local([x, _, z]: Position, rotation: i32) -> Option<[i32; 2]> {
    match rotation.rem_euclid(360) {
        0 => Some([x, z]),
        90 => Some([-z, x]),
        180 => Some([-x, -z]),
        270 => Some([z, -x]),
        _ => None,
    }
}

/// Template chests placed by each city piece; plain chests without loot are skipped.
fn city_containers(native: &Native, pack: &Pack) -> Vec<Container> {
    let chests = native.pieces.iter().flat_map(|piece| {
        let name = piece.template_id.as_deref().unwrap_or(&piece.name);
        let name = name.trim_start_matches("minecraft:");
        let chests = pack
            .templates
            .get(name)
            .map(|template| template.chests.as_slice());
        chests
            .unwrap_or_default()
            .iter()
            .map(move |chest| (piece, chest))
    });
    let mut containers = Vec::new();
    let usable = chests.filter(|(_, chest)| chest.loot_table.is_some() || !chest.items.is_empty());
    for (piece, chest) in usable.take(CITY_CONTAINER_LIMIT) {
        let Some([dx, dz]) = rotate_local(chest.position, piece.rotation) else {
            continue;
        };
        let [x, y, z] = piece.position.xyz();
        containers.push(Container {
            id: u32::try_from(containers.len()).unwrap_or(u32::MAX),
            piece: piece.id,
            x: x + dx,
            y: Some(y + chest.position[1]),
            z: z + dz,
            table: chest.loot_table.clone(),
            estimated: chest.loot_table.is_some(),
            fixed: chest.items.clone(),
        });
    }
    containers
}

/// City layouts carry their rotation and start at the top level instead of a variant.
fn city_variant(native: &Native) -> Option<Variant> {
    Some(Variant {
        rotation: native.rotation?,
        start: native.start?,
        ..Variant::default()
    })
}

impl Insight {
    pub(super) fn new(native: &Native, kind: Feature, pack: &Pack) -> Self {
        let city = kind == Feature::AncientCity;
        let containers: Vec<Container> = if city {
            city_containers(native, pack)
        } else {
            native.containers.iter().map(Container::from).collect()
        };
        let mut limits = native.limits.clone();
        if containers.iter().any(|container| container.estimated) {
            limits.extend([LOOT_SEED_ESTIMATED.to_owned()]);
        }
        let variant = native.variant.or_else(|| city_variant(native));
        let mut capabilities = native.capabilities.unwrap_or(Capabilities {
            variant: variant.is_some(),
            containers: false,
        });
        if city {
            capabilities = Capabilities {
                variant: true,
                containers: !containers.is_empty(),
            };
        }
        Self {
            supported: native.supported,
            truncated: native.truncated,
            variant,
            capabilities,
            pieces: native.pieces.iter().map(PieceInfo::from).collect(),
            containers,
            limits,
        }
    }

    pub fn containers(&self) -> impl ExactSizeIterator<Item = &Container> {
        self.containers.iter()
    }

    pub fn pieces(&self) -> impl ExactSizeIterator<Item = &PieceInfo> {
        self.pieces.iter()
    }

    pub fn variant(&self) -> Option<Variant> {
        self.variant
    }

    pub fn has_limit(&self, limit: &str) -> bool {
        self.limits.iter().any(|value| value == limit)
    }
}
