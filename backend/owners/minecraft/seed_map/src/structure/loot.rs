// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Predicted container loot: engine loot seeds, or estimated seeds for ancient city chests.

use super::{Container, details_query};
use crate::{DataDir, Feature, Marker, Renderer, World, assets};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, io::Read};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Loot {
    pub supported: bool,
    pub estimated: bool,
    pub truncated: bool,
    pub items: Vec<LootItem>,
    pub unresolved_tables: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct LootItem {
    pub id: String,
    pub count: u32,
    #[serde(default)]
    pub enchantments: Vec<Enchantment>,
    #[serde(default)]
    pub effect: Option<String>,
    #[serde(default)]
    pub duration: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Enchantment {
    pub id: String,
    pub level: u32,
}

impl LootItem {
    /// Stacks merge when everything but the count matches.
    fn same_kind(&self, other: &Self) -> bool {
        let mut mine = self.enchantments.clone();
        let mut theirs = other.enchantments.clone();
        mine.sort();
        theirs.sort();
        self.id == other.id
            && mine == theirs
            && self.effect == other.effect
            && self.duration == other.duration
    }
}

/// Merges equal stacks in first-seen order, as the original loot list did.
pub fn merge(items: Vec<LootItem>) -> Vec<LootItem> {
    let mut merged: Vec<LootItem> = Vec::new();
    for item in items {
        match merged.iter_mut().find(|known| known.same_kind(&item)) {
            Some(known) => known.count += item.count,
            None => merged.push(item),
        }
    }
    merged
}

/// The original seeds ancient city chests from the world seed and the chest position.
fn city_loot_seed(seed: u64, [x, y, z]: [i32; 3]) -> u64 {
    let [x, y, z] = [x, y, z].map(|v| i64::from(v) as u64);
    let mut value = seed ^ x.rotate_left(17) ^ y.rotate_left(31) ^ z.rotate_left(47);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn fixed_loot(container: &Container) -> Loot {
    let items = container.fixed.iter().map(|item| LootItem {
        id: item.id.clone(),
        count: item.count,
        enchantments: Vec::new(),
        effect: None,
        duration: None,
    });
    Loot {
        supported: true,
        items: items.collect(),
        ..Loot::default()
    }
}

fn city_table(version: i32, table: &str) -> Result<String, String> {
    let compressed =
        assets::city_loot(version).ok_or("Ancient city loot is not bundled for this version")?;
    let mut text = String::new();
    GzDecoder::new(compressed)
        .read_to_string(&mut text)
        .map_err(|error| error.to_string())?;
    let tables: HashMap<String, serde_json::Value> =
        serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let table = tables
        .get(table)
        .ok_or_else(|| format!("Ancient city loot table {table} is not bundled"))?;
    Ok(table.to_string())
}

impl Renderer {
    /// Generates one container's loot; fixed template contents need no engine call.
    pub async fn loot(
        &self,
        root: &DataDir,
        world: World,
        marker: Marker,
        container: &Container,
    ) -> Result<Loot, String> {
        if !container.fixed.is_empty() {
            return Ok(fixed_loot(container));
        }
        let reply = if marker.kind == Feature::AncientCity {
            self.city_loot(root, world, container).await?
        } else {
            let mut query = details_query(world, marker);
            query["container"] = container.id.into();
            self.0.details(root, query).await?
        };
        let mut loot: Loot = serde_json::from_value(reply).map_err(|error| error.to_string())?;
        loot.items = merge(loot.items);
        Ok(loot)
    }

    async fn city_loot(
        &self,
        root: &DataDir,
        world: World,
        container: &Container,
    ) -> Result<serde_json::Value, String> {
        let table = container
            .table
            .as_deref()
            .ok_or("Ancient city loot table is unavailable")?;
        let at = [container.x, container.y.unwrap_or_default(), container.z];
        let mut command = world.command("loot");
        command["table"] = city_table(world.version, table)?.into();
        command["loot_seed"] = city_loot_seed(world.seed as u64, at).to_string().into();
        self.0.call(root, command).await
    }
}
