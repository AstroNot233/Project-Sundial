// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{Channel, Platform, Target, VersionRecord};
use axlauncher_spi::curseforge::ModLoaderType;
use axlauncher_spi::modrinth::{UpdateFilters, VersionType};

pub struct GameTarget {
    pub minecraft: String,
    pub loader: Option<String>,
}

#[axlauncher_attributes::compat_scope]
pub fn target(game: &GameTarget) -> Option<Target> {
    let kind = game.loader.as_deref()?.trim().to_ascii_lowercase();
    let loaders: &[&str] = match kind.as_str() {
        "fabric" => &["fabric"],
        "quilt" => &["quilt", "fabric"],
        "forge" => &["forge"],
        #[compat(
            reason = "Include Forge mods for NeoForge 1.20.1 transitional binary compatibility",
            remove_when = "NeoForge 1.20.1 cross-loading of Forge mods is no longer supported"
        )]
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

pub fn modrinth(target: &Target) -> UpdateFilters {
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

pub fn curseforge(target: &Target) -> Vec<ModLoaderType> {
    target
        .loaders()
        .iter()
        .filter_map(|loader| match loader.as_str() {
            "forge" => Some(ModLoaderType::Forge),
            "fabric" => Some(ModLoaderType::Fabric),
            "quilt" => Some(ModLoaderType::Quilt),
            "neoforge" => Some(ModLoaderType::NeoForge),
            _ => None,
        })
        .collect()
}

/// A filtered CurseForge result can establish loader support without a loader tag.
pub(crate) fn matches_mod_target(
    record: &VersionRecord,
    target: &Target,
    curseforge_loader_filtered: bool,
) -> bool {
    if !record
        .game_versions
        .iter()
        .any(|game| game == target.minecraft())
    {
        return false;
    }
    match record.reference.platform() {
        Some(Platform::Modrinth) => record
            .loaders
            .iter()
            .any(|loader| target.loaders().contains(loader)),
        Some(Platform::CurseForge) => {
            curseforge_loader_filtered
                || target.loaders().iter().any(|loader| {
                    record
                        .game_versions
                        .iter()
                        .any(|tag| tag.eq_ignore_ascii_case(loader))
                })
        }
        None => false,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/instance_content/src/targets.rs"]
mod tests;
