// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The rule table that sorts instance files into export categories.

mod pattern;

/// A rule-defined category of instance files, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExportCategory {
    GameSettings,
    PersonalRecords,
    OptiFine,
    OldResources,
    MapRecords,
    JeiRecords,
    EmiRecords,
    PatchouliRecords,
    Mods,
    ModConfig,
    DefaultConfig,
    ImportantData,
    ResourcePacks,
    ShaderPacks,
    Worlds,
    Screenshots,
    Schematics,
    Recordings,
    Servers,
    Other,
}

impl ExportCategory {
    /// Packs and worlds in this category are chosen one by one.
    pub fn splits_by_entry(self) -> bool {
        matches!(self, Self::ResourcePacks | Self::ShaderPacks | Self::Worlds)
    }

    /// A new export starts with this category selected.
    pub fn selected_by_default(self) -> bool {
        RULES
            .iter()
            .find(|rule| rule.category == self)
            .is_some_and(|rule| rule.selected)
    }
}

struct Rule {
    category: ExportCategory,
    selected: bool,
    paths: &'static [&'static str],
    /// Paths below the rule that selecting its category leaves out.
    held_back: &'static [&'static str],
    /// Exceptions to `held_back`.
    kept: &'static [&'static str],
}

impl Rule {
    const fn new(category: ExportCategory, selected: bool, paths: &'static [&'static str]) -> Self {
        Self {
            category,
            selected,
            paths,
            held_back: &[],
            kept: &[],
        }
    }

    const fn holding_back(
        self,
        held_back: &'static [&'static str],
        kept: &'static [&'static str],
    ) -> Self {
        Self {
            held_back,
            kept,
            ..self
        }
    }
}

use ExportCategory as C;

/// The first rule whose paths match a file decides its category.
const RULES: &[Rule] = &[
    Rule::new(
        C::GameSettings,
        true,
        &["options.txt", "configureddefaults/"],
    ),
    Rule::new(
        C::PersonalRecords,
        false,
        &["hotbar.nbt", "command_history.txt"],
    ),
    Rule::new(C::OptiFine, true, &["optionsof.txt", "optionsshaders.txt"]),
    Rule::new(C::OldResources, false, OLD_RESOURCES),
    Rule::new(C::MapRecords, false, MAP_RECORDS),
    Rule::new(C::JeiRecords, false, &["config/jei/world/"]),
    Rule::new(C::EmiRecords, false, &["emi.json"]),
    Rule::new(C::PatchouliRecords, false, &["patchouli_data.json"]),
    Rule::new(C::Mods, true, &["mods/", "coremods/", "lib/", "plugins/"]).holding_back(
        &[
            "mods/.connector/",
            "mods/mcef-libraries/",
            "mods/mcef-cache/",
        ],
        &[],
    ),
    Rule::new(C::ModConfig, true, MOD_CONFIG).holding_back(
        MOD_CONFIG_HELD_BACK,
        &[
            "config/worldedit/worldedit.properties",
            "config/spark/config.json",
        ],
    ),
    Rule::new(C::DefaultConfig, true, &["defaultconfigs/"]),
    Rule::new(C::ImportantData, true, IMPORTANT_DATA).holding_back(IMPORTANT_DATA_HELD_BACK, &[]),
    Rule::new(C::ResourcePacks, true, &["resourcepacks/", "texturepacks/"]),
    Rule::new(C::ShaderPacks, true, &["shaderpacks/"]),
    Rule::new(C::Worlds, false, &["saves/"]),
    Rule::new(C::Screenshots, false, &["screenshots/"]),
    Rule::new(C::Schematics, false, &["schematics/"]),
    Rule::new(
        C::Recordings,
        false,
        &["replay_recordings/", "replay_videos/"],
    ),
    Rule::new(C::Servers, false, &["servers.dat"]),
];

const OLD_RESOURCES: &[&str] = &[
    "mods/**/*.disabled",
    "mods/**/*.old",
    "coremods/**/*.disabled",
    "coremods/**/*.old",
    "lib/**/*.disabled",
    "lib/**/*.old",
    "plugins/**/*.disabled",
    "plugins/**/*.old",
];

const MAP_RECORDS: &[&str] = &[
    "journeymap/data/",
    "xaero/",
    "XaeroWaypoints/",
    "XaeroWorldMap/",
];

const MOD_CONFIG: &[&str] = &[
    "config/",
    "journeymap/config/",
    "journeymap/server/",
    "TrashSlotSaveState.json",
    "customfov.txt",
    "gg.essential.mod/",
    "essential/",
    "paragliderSettings.nbt",
    "local/client_config.json",
    "local/ftbl.json",
    "local/client/sidebar_buttons.json",
    "local/client/ftbutilities.cfg",
    "local/client/ftblib.cfg",
    "local/client/xencraft.cfg",
    "liteloader.properties",
    "default_reference.xml",
    "CustomSkinLoader/CustomSkinLoader.json",
];

const MOD_CONFIG_HELD_BACK: &[&str] = &[
    "config/worldedit/",
    "config/spark/",
    "essential/*/",
    "essential/*.jar*",
    "essential/screenshot-checksum-caches.json",
];

const IMPORTANT_DATA: &[&str] = &[
    "addons/",
    "multiblocked/",
    "modpack-update-checker/",
    "global_packs/",
    "global_resource_packs/",
    "global_data_packs/",
    "optional_data_packs/",
    "maps/",
    "icon.png",
    "mods-resourcepacks/",
    "matmos/",
    "resource_assorts/",
    "resource_assorts.json",
    "patchouli_books/",
    "datapacks/",
    "kubejs*/",
    "openloader/",
    "worldshape/",
    "resources/",
    "scripts/",
    "structures/",
    "fontfiles/",
    "oresources/",
    "packmenu/",
    "craftpresence/",
    "pointblanks/",
    "template*/",
];

const IMPORTANT_DATA_HELD_BACK: &[&str] = &[
    "kubejs*/probe/",
    "kubejs*/exported/",
    "kubejs*/jsconfig.json",
    "kubejs*/README.txt",
    "template*/playerdata/",
    "template*/stats/",
];

/// Paths no pack may carry: launcher state, game runtime, logs and credentials.
/// Each pattern also covers everything below a matching directory.
const PROTECTED: &[&str] = &[
    ".axlprofile",
    ".axlpack",
    ".axl-pack-backup",
    ".axl-runtime",
    ".axlcache",
    ".axl-staging",
    ".axlauncher-staging",
    "AXLauncher",
    "**/*.axl-old",
    "changes.json",
    "data/names.sqlite3",
    "content-names.sqlite3",
    "content-names.sqlite3.xz",
    "versions",
    "libraries",
    "assets",
    "*-natives",
    ".fabric",
    ".mixin.out",
    "structureCacheV1",
    "logs",
    "crash-reports",
    "**/*.log",
    "**/*.dat_old",
    "**/*.BakaCoreInfo",
    "**/.DS_Store*",
    "__MACOSX",
    ".git",
    "PCL",
    "avatar-cache",
    "cosmetic-cache",
    "modrinth_logs",
    "launcher_logs",
    "hmclversion.cfg",
    "log4j2.xml",
    "essential/microsoft_accounts.json*",
    "config/accountsx",
    "accounts.json",
    "launcher_accounts.json",
    "launcher_profiles.json",
];

/// Whether a path must stay out of every pack.
pub(super) fn protected(path: &str) -> bool {
    PROTECTED
        .iter()
        .any(|pattern| pattern::covers(pattern, path))
}

/// The category of one file and whether selecting the category selects it.
pub(super) fn classify(path: &str) -> (ExportCategory, bool) {
    let Some(rule) = RULES.iter().find(|rule| matches_any(rule.paths, path)) else {
        return (ExportCategory::Other, true);
    };
    let follows = !matches_any(rule.held_back, path) || matches_any(rule.kept, path);
    (rule.category, follows)
}

/// The pack or world folder that holds a file of a category chosen per entry.
pub(super) fn entry(category: ExportCategory, path: &str) -> Option<String> {
    if !category.splits_by_entry() {
        return None;
    }
    let mut segments = path.splitn(3, '/');
    let folder = segments.next()?;
    let name = segments.next()?;
    Some(format!("{folder}/{name}"))
}

fn matches_any(patterns: &[&str], path: &str) -> bool {
    patterns
        .iter()
        .any(|pattern| pattern::matches(pattern, path))
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/core/src/desktop/modpacks/export/categories.rs"]
mod tests;
