// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn path_rules_keep_categories_and_held_back_files_distinct() {
    for (path, category, follows) in [
        ("options.txt", C::GameSettings, true),
        ("configureddefaults/options.txt", C::GameSettings, true),
        ("essential/config.json", C::ModConfig, true),
        ("essential/sub/config.json", C::ModConfig, false),
        ("config/a.toml", C::ModConfig, true),
        ("defaultconfigs/a.toml", C::DefaultConfig, true),
        ("config/jei/world/a.json", C::JeiRecords, true),
        ("config/worldedit/worldedit.properties", C::ModConfig, true),
        ("config/worldedit/sessions/a", C::ModConfig, false),
        ("config/spark/config.json", C::ModConfig, true),
        ("config/spark/tmp", C::ModConfig, false),
        ("kubejs/probe/a", C::ImportantData, false),
        ("kubejs-extra/exported/a", C::ImportantData, false),
        ("template-x/playerdata/a", C::ImportantData, false),
        ("kubejs/server_scripts/a.js", C::ImportantData, true),
        ("mods/a.jar", C::Mods, true),
        ("mods/a.jar.disabled", C::OldResources, true),
        ("mods/sub/a.jar.old", C::OldResources, true),
        ("mods/.connector/a.jar", C::Mods, false),
        ("mods/mcef-cache/a", C::Mods, false),
        ("datapacks/a.zip", C::ImportantData, true),
        ("saves/world/datapacks/a.zip", C::Worlds, true),
        ("journeymap/data/a", C::MapRecords, true),
        ("shaderpacks/a.zip.txt", C::ShaderPacks, true),
        ("servers.dat", C::Servers, true),
        ("config-extra/a", C::Other, true),
        ("unknown.txt", C::Other, true),
    ] {
        assert_eq!(classify(path), (category, follows), "{path}");
    }
}

#[test]
fn protected_paths_cover_launcher_runtime_logs_and_credentials() {
    for path in [
        ".axlprofile",
        ".axlcache",
        ".axl-staging/mods/a.jar",
        "mods/a.jar.axl-old",
        "changes.json",
        "Essential/Microsoft_Accounts.json",
        "assets/a",
        "versions/v/a.json",
        "linux-natives/a.so",
        ".fabric/a",
        "PCL/a",
        "logs/latest.log",
        "a/b.log",
        "x.dat_old",
        "a/.DS_Store-x",
        "config/accountsx/a.json",
        "launcher_profiles.json",
    ] {
        assert!(protected(path), "{path}");
    }
    for path in [
        "config/profile.json",
        "mods/a.jar.old",
        "defaultconfigs/a",
        "essential/config.json",
        "natives-data/a",
        "options.txt",
        "saves/world/level.dat",
    ] {
        assert!(!protected(path), "{path}");
    }
}

#[test]
fn glob_stars_obey_segment_boundaries() {
    assert!(pattern::matches("mods/**/*.old", "mods/a.old"));
    assert!(pattern::matches("mods/**/*.old", "mods/a/b.old"));
    assert!(!pattern::matches("essential/*.jar*", "essential/a/b.jar"));
    assert!(pattern::matches("essential/*/", "essential/a/b/c"));
    assert!(!pattern::matches("essential/*/", "essential/a"));
    assert!(!pattern::matches("kubejs*/probe/", "kubejs/a/probe/b"));
    assert!(!pattern::matches("config/", "config"));
}

#[test]
fn packs_and_worlds_are_grouped_by_their_folder() {
    assert_eq!(
        entry(C::ResourcePacks, "resourcepacks/folder/assets/a"),
        Some("resourcepacks/folder".into())
    );
    assert_eq!(
        entry(C::Worlds, "saves/World/region/r.0.0.mca"),
        Some("saves/World".into())
    );
    assert_eq!(entry(C::Mods, "mods/a.jar"), None);
    assert!(C::GameSettings.selected_by_default());
    assert!(!C::Worlds.selected_by_default());
    assert!(!C::Other.selected_by_default());
}
