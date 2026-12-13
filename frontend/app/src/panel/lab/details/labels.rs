// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Translated structure, piece, loot table and effect names, keeping upstream identifiers apart.

use crate::i18n::{language, tr};
use crate::panel::lab::biomes::{BIOMES, biome};
use crate::panel::lab::items::Items;
use axlauncher_core::desktop::seed_map::{Feature, structure::Variant};
use axlauncher_ui::App;
use keys::{end_key, piece_key, ship_key, table_key};

mod keys;

/// Vanilla names the curses differently from their enchantment ids.
pub(super) fn enchantment_name(id: &str, items: &Items, cx: &App) -> String {
    let path = id.trim_start_matches("minecraft:");
    let path = match path {
        "curse_of_binding" => "binding_curse",
        "curse_of_vanishing" => "vanishing_curse",
        other => other,
    };
    items
        .translate(&format!("enchantment.minecraft.{path}"), language(cx))
        .unwrap_or_else(|| tr(cx, "seed-map.names.unknown-enchantment").to_owned())
}

pub(super) fn enchantment_level(level: u32, items: &Items, cx: &App) -> String {
    items
        .translate(&format!("enchantment.level.{level}"), language(cx))
        .unwrap_or_else(|| level.to_string())
}

pub(super) fn effect_text(effect: &str, duration: Option<u32>, items: &Items, cx: &App) -> String {
    let path = effect.trim_start_matches("minecraft:");
    let name = items
        .translate(&format!("effect.minecraft.{path}"), language(cx))
        .unwrap_or_else(|| tr(cx, "seed-map.names.unknown-effect").to_owned());
    let time = duration
        .filter(|_| !is_instant(effect))
        .and_then(effect_duration);
    match time {
        Some(time) => tr(cx, "seed-map.details.effect-duration")
            .replace("{name}", &name)
            .replace("{duration}", &time),
        None => name,
    }
}

/// Shipwreck templates in the engine's start order; the second half is degraded.
const SHIP_TEMPLATES: [&str; 10] = [
    "with_mast",
    "upsidedown_full",
    "upsidedown_fronthalf",
    "upsidedown_backhalf",
    "sideways_full",
    "sideways_fronthalf",
    "sideways_backhalf",
    "rightsideup_full",
    "rightsideup_fronthalf",
    "rightsideup_backhalf",
];
/// Beached shipwrecks pick from this subset of the template list.
const BEACHED_STARTS: [usize; 11] = [0, 4, 5, 6, 7, 8, 9, 10, 17, 18, 19];
const OCEAN_BIOMES: [i32; 10] = [0, 10, 24, 44, 45, 46, 47, 48, 49, 50];

fn numbered(key: &'static str, number: impl std::fmt::Display, cx: &App) -> String {
    tr(cx, key).replace("{number}", &number.to_string())
}

/// The biome's template slug, such as `snowy_plains`.
fn biome_slug(id: i32) -> Option<String> {
    let id = u8::try_from(id).ok()?;
    let key = BIOMES.iter().find(|entry| entry.id == id)?.key;
    Some(key.rsplit('.').next()?.replace('-', "_"))
}

fn with_biome(name: String, biome_id: i32, cx: &App) -> String {
    let Some(id) = u8::try_from(biome_id)
        .ok()
        .filter(|id| BIOMES.iter().any(|b| b.id == *id))
    else {
        return name;
    };
    let label = tr(cx, biome(id).1);
    tr(cx, "seed-map.names.biome-name")
        .replace("{biome}", label)
        .replace("{name}", &name)
}

/// Trailing decimal digits of `text`, parsed.
fn trailing_number(text: &str) -> Option<u32> {
    let digits = text.rsplit(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse().ok()
}

fn template_piece(id: &str, variant: Option<&Variant>, cx: &App) -> Option<String> {
    if let Some(rest) = id.strip_prefix("ruined_portal/") {
        let giant = rest.starts_with("giant_");
        let key = if giant {
            "seed-map.names.giant-portal"
        } else {
            "seed-map.names.portal"
        };
        return Some(numbered(key, trailing_number(rest)?, cx));
    }
    if let Some(rest) = id.strip_prefix("nether_fossils/fossil_") {
        return Some(numbered(
            "seed-map.names.fossil",
            rest.parse::<u32>().ok()?,
            cx,
        ));
    }
    if let Some(rest) = id.strip_prefix("shipwreck/") {
        let (base, degraded) = rest
            .strip_suffix("_degraded")
            .map_or((rest, false), |b| (b, true));
        let label = tr(cx, ship_key(base)?).to_owned();
        return Some(if degraded {
            tr(cx, "seed-map.names.degraded").replace("{name}", &label)
        } else {
            label
        });
    }
    camp_piece(id, variant, cx)
}

fn camp_piece(id: &str, variant: Option<&Variant>, cx: &App) -> Option<String> {
    if let Some(rest) = id.strip_prefix("abandoned_camp/tent/") {
        let label = numbered("seed-map.names.tent", trailing_number(rest)?, cx);
        return Some(with_biome(label, variant.map_or(-1, |v| v.biome), cx));
    }
    let rest = id.strip_prefix("abandoned_camp/camp/")?;
    let (slug, file) = rest.split_once('/')?;
    let number = trailing_number(file)?;
    let key = ["barrel", "chest", "special"]
        .into_iter()
        .find(|kind| file.contains(&format!("_{kind}_")))
        .map_or("seed-map.names.campsite", |kind| match kind {
            "barrel" => "seed-map.names.campsite-barrel",
            "chest" => "seed-map.names.campsite-chest",
            _ => "seed-map.names.campsite-special",
        });
    let biome_id = BIOMES
        .iter()
        .find(|entry| biome_slug(i32::from(entry.id)).as_deref() == Some(slug))
        .map_or(-1, |entry| i32::from(entry.id));
    Some(with_biome(numbered(key, number, cx), biome_id, cx))
}

/// A translated piece name; unknown pieces fall back to a generic label.
pub(super) fn piece(kind: Feature, name: &str, variant: Option<&Variant>, cx: &App) -> String {
    let id = name.trim_start_matches("minecraft:");
    if let Some(key) = piece_key(id) {
        return tr(cx, key).to_owned();
    }
    let end = id.trim_start_matches("end_city/");
    if let Some(key) = end_key(end).filter(|_| kind == Feature::EndCity) {
        return tr(cx, key).to_owned();
    }
    template_piece(id, variant, cx)
        .unwrap_or_else(|| tr(cx, "seed-map.names.unknown-piece").to_owned())
}

/// The upstream template identifier with abandoned camp biome placeholders filled in.
pub(super) fn piece_id(name: &str, variant: Option<&Variant>) -> Option<String> {
    if !name.contains('%') {
        return (name != "unknown").then(|| name.to_owned());
    }
    if !name.starts_with("abandoned_camp/tent/%s/tent_%s_") {
        return None;
    }
    let slug = biome_slug(variant?.biome)?;
    Some(name.replace("%s", &slug))
}

/// A variant's name and template id, as the overview lists it.
pub(super) fn variant(
    kind: Feature,
    value: &Variant,
    pieces: &[String],
    cx: &App,
) -> Option<(String, Option<String>)> {
    let start = value.start;
    if start < 0 || start == 255 {
        return None;
    }
    match kind {
        Feature::Bastion => bastion_variant(start, cx),
        Feature::Village => village_variant(value, cx),
        Feature::RuinedPortal if (1..=if value.giant { 3 } else { 10 }).contains(&start) => {
            let (prefix, key) = if value.giant {
                ("giant_", "seed-map.names.giant-portal")
            } else {
                ("", "seed-map.names.portal")
            };
            Some((
                numbered(key, start, cx),
                Some(format!("{prefix}ruined_portal_{start}")),
            ))
        }
        Feature::AncientCity if (1..=3).contains(&start) => Some((
            numbered("seed-map.names.city-center", start, cx),
            Some(format!("city_center_{start}")),
        )),
        Feature::TrialChambers if start < 2 => Some((
            numbered("seed-map.names.trial-end", start + 1, cx),
            Some(format!("corridor/end_{}", start + 1)),
        )),
        Feature::NetherFossil if start < 14 => Some((
            numbered("seed-map.names.fossil", start + 1, cx),
            Some(format!("fossil_{}", start + 1)),
        )),
        Feature::AbandonedCamp if (1..=10).contains(&start) => Some((
            with_biome(numbered("seed-map.names.tent", start, cx), value.biome, cx),
            piece_id(
                &format!("abandoned_camp/tent/%s/tent_%s_{start}"),
                Some(value),
            ),
        )),
        Feature::Shipwreck => ship_variant(value, pieces, cx),
        _ => None,
    }
}

fn bastion_variant(start: i32, cx: &App) -> Option<(String, Option<String>)> {
    let keys = [
        ("seed-map.names.units", "units"),
        ("seed-map.names.stable", "hoglin_stable"),
        ("seed-map.names.treasure", "treasure"),
        ("seed-map.names.bastion-bridge", "bridge"),
    ];
    let &(key, id) = keys.get(usize::try_from(start).ok()?)?;
    Some((tr(cx, key).to_owned(), Some(id.to_owned())))
}

fn village_variant(value: &Variant, cx: &App) -> Option<(String, Option<String>)> {
    let (name, range) = match value.biome {
        1 | 177 => ("plains", 0..=3),
        2 => ("desert", 1..=3),
        35 => ("savanna", 1..=4),
        5 => ("taiga", 1..=2),
        12 => ("snowy", 1..=3),
        _ => return None,
    };
    let start = value.start;
    if !range.contains(&start) {
        return None;
    }
    let id = if name == "plains" && start == 0 {
        "plains_fountain_01".to_owned()
    } else {
        format!("{name}_meeting_point_{start}")
    };
    let label = if start == 0 {
        numbered("seed-map.names.fountain", start, cx)
    } else {
        numbered("seed-map.names.meeting", start, cx)
    };
    Some((with_biome(label, value.biome, cx), Some(id)))
}

fn ship_variant(value: &Variant, pieces: &[String], cx: &App) -> Option<(String, Option<String>)> {
    let actual = pieces
        .iter()
        .find(|name| name.starts_with("shipwreck/"))
        .cloned();
    let start = usize::try_from(value.start).ok()?;
    let index = if OCEAN_BIOMES.contains(&value.biome) {
        Some(start)
    } else {
        BEACHED_STARTS.get(start).copied()
    };
    let template = index.and_then(|index| {
        let base = SHIP_TEMPLATES.get(index % SHIP_TEMPLATES.len())?;
        Some(if index >= SHIP_TEMPLATES.len() {
            format!("shipwreck/{base}_degraded")
        } else {
            format!("shipwreck/{base}")
        })
    });
    let id = actual.or(template)?;
    Some((piece(Feature::Shipwreck, &id, None, cx), Some(id)))
}

pub(super) fn rotation(degrees: i32, cx: &App) -> String {
    if degrees % 90 != 0 {
        return tr(cx, "seed-map.names.unknown-rotation").to_owned();
    }
    tr(cx, "seed-map.names.rotation").replace("{degrees}", &degrees.rem_euclid(360).to_string())
}

pub(super) fn mirror(value: i32, cx: &App) -> &'static str {
    match value {
        0 => tr(cx, "seed-map.names.no-mirror"),
        1 => tr(cx, "seed-map.names.mirrored"),
        _ => tr(cx, "seed-map.names.unknown-mirror"),
    }
}

/// Structures whose variant rotates; only ruined portals and igloos also mirror.
pub(super) fn has_rotation(kind: Feature) -> bool {
    matches!(
        kind,
        Feature::Village
            | Feature::Bastion
            | Feature::AncientCity
            | Feature::RuinedPortal
            | Feature::Igloo
            | Feature::Shipwreck
            | Feature::Outpost
            | Feature::DesertPyramid
            | Feature::JungleTemple
            | Feature::SwampHut
            | Feature::TrialChambers
            | Feature::AbandonedCamp
            | Feature::NetherFossil
    )
}

pub(super) fn has_mirror(kind: Feature) -> bool {
    matches!(kind, Feature::RuinedPortal | Feature::Igloo)
}

pub(super) fn table(id: &str, cx: &App) -> &'static str {
    let path = id.trim_start_matches("minecraft:");
    let name = path
        .strip_prefix("chests/")
        .or_else(|| path.strip_prefix("barrels/"))
        .filter(|name| !name.contains('/'));
    name.and_then(table_key)
        .map_or_else(|| tr(cx, "seed-map.names.unknown-table"), |key| tr(cx, key))
}

/// Ticks as `m:ss`; instant effects and empty durations show no time.
pub(super) fn effect_duration(ticks: u32) -> Option<String> {
    let seconds = (ticks > 0).then_some(ticks / 20)?;
    Some(format!("{}:{:02}", seconds / 60, seconds % 60))
}

pub(super) fn is_instant(effect: &str) -> bool {
    matches!(
        effect.trim_start_matches("minecraft:"),
        "instant_health" | "instant_damage" | "saturation"
    )
}
