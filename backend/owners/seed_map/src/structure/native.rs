// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The engine's structure details reply and the bundled template packs, as deserialized.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub(super) type Position = [i32; 3];

const fn yes() -> bool {
    true
}

#[derive(Deserialize)]
pub(crate) struct Native {
    #[serde(default = "yes")]
    pub supported: bool,
    pub pieces: Vec<Piece>,
    #[serde(default)]
    pub variant: Option<Variant>,
    #[serde(default)]
    pub containers: Vec<Chest>,
    #[serde(default)]
    pub limits: Vec<String>,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub capabilities: Option<Capabilities>,
    /// Ancient city layouts report their rotation and start beside the pieces.
    #[serde(default)]
    pub rotation: Option<i32>,
    #[serde(default)]
    pub start: Option<i32>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Capabilities {
    pub variant: bool,
    pub containers: bool,
}

#[derive(Deserialize)]
pub(crate) struct Chest {
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub piece: usize,
    pub x: i32,
    pub z: i32,
    #[serde(default)]
    pub table: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Variant {
    pub start: i32,
    pub rotation: i32,
    pub mirror: i32,
    pub biome: i32,
    pub abandoned: bool,
    pub giant: bool,
    pub underground: bool,
    pub air_pocket: bool,
    pub basement: bool,
    pub cracked: bool,
    pub size: i32,
    pub offset: Coord,
}

/// Accepts both `{x, y, z}` objects and `[x, y, z]` arrays, as the engine emits both.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Coord {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Coord {
    pub fn xyz(self) -> Position {
        [self.x, self.y, self.z]
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Piece {
    #[serde(default)]
    pub id: usize,
    pub name: String,
    pub position: Coord,
    pub rotation: i32,
    pub min: Option<Coord>,
    pub max: Option<Coord>,
    pub position_known: Option<bool>,
    #[serde(default)]
    pub end_portal_room: bool,
    pub portal_eyes: Option<u8>,
    #[serde(default)]
    pub template_id: Option<String>,
}

#[derive(Deserialize, Default)]
pub(crate) struct Pack {
    pub templates: HashMap<String, Template>,
    #[serde(rename = "textureColors")]
    pub colors: HashMap<String, [f32; 3]>,
}

#[derive(Deserialize)]
pub(crate) struct Template {
    pub size: Position,
    pub palette: Vec<State>,
    pub blocks: Vec<[i32; 4]>,
    #[serde(rename = "overwriteAir")]
    pub overwrite_air: bool,
    #[serde(default)]
    pub chests: Vec<TemplateChest>,
}

#[derive(Deserialize)]
pub(crate) struct State {
    pub name: String,
}

/// A chest inside a template, with a loot table or fixed contents.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TemplateChest {
    pub position: Position,
    #[serde(default)]
    pub loot_table: Option<String>,
    #[serde(default)]
    pub items: Vec<FixedItem>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct FixedItem {
    pub id: String,
    pub count: u32,
}
