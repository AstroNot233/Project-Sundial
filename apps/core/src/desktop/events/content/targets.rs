// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Channel, Target};
use axlauncher_spi::modrinth::{UpdateFilters, VersionType};

pub(super) struct GameTarget {
    pub minecraft: String,
    pub loader: Option<String>,
}

pub(super) fn target(game: &GameTarget) -> Option<Target> {
    let kind = game.loader.as_deref()?.trim().to_ascii_lowercase();
    let loaders: &[&str] = match kind.as_str() {
        "fabric" => &["fabric"],
        "quilt" => &["quilt", "fabric"],
        "forge" => &["forge"],
        "neoforge" if game.minecraft == "1.20.1" => &["neoforge", "forge"],
        "neoforge" => &["neoforge"],
        "legacy-fabric" => &["legacy-fabric"],
        _ => return None,
    };
    Some(Target::new(
        loaders.iter().map(ToString::to_string).collect(),
        game.minecraft.clone(),
        Channel::Release,
    ))
}

pub(super) fn modrinth(target: &Target) -> UpdateFilters {
    let channels = match target.channel() {
        Channel::Release => vec![VersionType::Release],
        Channel::Beta => vec![VersionType::Release, VersionType::Beta],
        Channel::Alpha => vec![VersionType::Release, VersionType::Beta, VersionType::Alpha],
    };
    UpdateFilters {
        game_versions: Some(vec![target.minecraft().to_owned()]),
        loaders: Some(target.loaders().to_vec()),
        version_types: Some(channels),
    }
}

pub(super) fn curseforge(target: &Target) -> Vec<u8> {
    target
        .loaders()
        .iter()
        .filter_map(|loader| match loader.as_str() {
            "forge" => Some(1),
            "fabric" => Some(4),
            "quilt" => Some(5),
            "neoforge" => Some(6),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/src/desktop/events/content/targets.rs"]
mod tests;
