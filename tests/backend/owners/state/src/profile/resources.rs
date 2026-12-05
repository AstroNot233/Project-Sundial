// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::path::Path;

use super::{
    ResourceKind, ToggleState, count_enabled_mods, scan_kind, scan_resources, toggle_state,
};
use crate::test_support::TempRoot;

fn put(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    fs::write(path, bytes).expect("fixture");
}

fn inventory(root: &Path) -> Vec<(String, ResourceKind, Option<bool>)> {
    scan_resources(root)
        .expect("scan")
        .into_iter()
        .map(|resource| (resource.relative_path, resource.kind, resource.enabled))
        .collect()
}

#[test]
fn an_empty_game_directory_has_no_resources() {
    let temp = TempRoot::new();

    let resources = scan_resources(temp.path()).expect("scan");

    assert!(resources.is_empty());
}

#[test]
fn mods_and_packs_keep_their_kind_and_enabled_state() {
    let temp = TempRoot::new();
    put(temp.path(), "mods/sodium.jar", b"mod");
    put(temp.path(), "mods/old.jar.disabled", b"mod");
    put(temp.path(), "mods/notes.txt", b"ignored");
    put(temp.path(), "resourcepacks/pack.zip", b"pack");
    put(temp.path(), "shaderpacks/shiny.zip.disabled", b"shader");
    put(temp.path(), "datapacks/data.ZIP", b"data");
    assert_eq!(count_enabled_mods(temp.path()).unwrap(), 1);

    let kind =
        |name: &str, kind: ResourceKind, enabled: bool| (name.to_owned(), kind, Some(enabled));
    assert_eq!(
        inventory(temp.path()),
        [
            kind("datapacks/data.ZIP", ResourceKind::DataPack, true),
            kind("mods/old.jar.disabled", ResourceKind::Mod, false),
            kind("mods/sodium.jar", ResourceKind::Mod, true),
            kind("resourcepacks/pack.zip", ResourceKind::ResourcePack, true),
            kind(
                "shaderpacks/shiny.zip.disabled",
                ResourceKind::ShaderPack,
                false
            ),
        ]
    );
}

#[test]
fn schematics_recurse_and_need_a_known_suffix() {
    let temp = TempRoot::new();
    put(temp.path(), "schematics/house.litematic", b"schematic");
    put(temp.path(), "schematics/nested/castle.schem", b"schematic");
    put(temp.path(), "schematics/readme.txt", b"ignored");

    let inventory = inventory(temp.path());

    assert_eq!(inventory.len(), 2);
    assert!(inventory.contains(&(
        "schematics/house.litematic".to_owned(),
        ResourceKind::Schematic,
        Some(true)
    )));
    assert!(inventory.contains(&(
        "schematics/nested/castle.schem".to_owned(),
        ResourceKind::Schematic,
        Some(true)
    )));
}

#[test]
fn a_world_is_recognised_by_its_level_file() {
    let temp = TempRoot::new();
    put(temp.path(), "saves/Overworld/level.dat", b"level");
    fs::create_dir_all(temp.path().join("saves").join("Empty")).expect("directory");
    fs::create_dir_all(temp.path().join("saves").join("NotAWorld")).expect("directory");
    fs::write(
        temp.path().join("saves").join("NotAWorld").join("icon.png"),
        b"icon",
    )
    .expect("icon");

    let inventory = inventory(temp.path());

    assert_eq!(
        inventory,
        [("saves/Overworld".to_owned(), ResourceKind::World, None)]
    );
}

#[test]
fn screenshots_are_png_files_without_an_enabled_state() {
    let temp = TempRoot::new();
    put(temp.path(), "screenshots/2026-01-01_12.00.00.png", b"image");
    put(temp.path(), "screenshots/notes.txt", b"ignored");

    let inventory = inventory(temp.path());

    assert_eq!(
        inventory,
        [(
            "screenshots/2026-01-01_12.00.00.png".to_owned(),
            ResourceKind::Screenshot,
            None
        )]
    );
}

#[test]
fn the_inventory_reports_file_size_and_modification_time_and_sorts_by_path() {
    let temp = TempRoot::new();
    put(temp.path(), "mods/zeta.jar", b"12345");
    put(temp.path(), "mods/alpha.jar", b"1");
    put(temp.path(), "screenshots/a.png", b"123");

    let resources = scan_resources(temp.path()).expect("scan");

    let paths: Vec<&str> = resources
        .iter()
        .map(|resource| resource.relative_path.as_str())
        .collect();
    assert_eq!(
        paths,
        ["mods/alpha.jar", "mods/zeta.jar", "screenshots/a.png"]
    );
    assert_eq!(resources[0].size_bytes, Some(1));
    assert_eq!(resources[1].size_bytes, Some(5));
    assert_eq!(resources[2].size_bytes, Some(3));
    for resource in resources {
        let metadata = fs::metadata(temp.path().join(&resource.relative_path)).unwrap();
        assert_eq!(resource.modified, Some(metadata.modified().unwrap()));
    }
}

#[test]
fn a_single_kind_matches_the_same_entries_in_the_full_inventory() {
    let temp = TempRoot::new();
    let root = temp.path();
    for path in [
        "mods/zeta.jar",
        "mods/alpha.JAR.disabled",
        "mods/ignored.txt",
        "mods/nested/ignored.jar",
        "resourcepacks/textures.zip",
        "shaderpacks/shiny.zip",
        "schematics/nested/castle.schem",
        "screenshots/world.png",
        "datapacks/global.zip",
        "saves/Overworld/level.dat",
        "saves/Overworld/datapacks/terrain.zip",
        "saves/Incomplete/datapacks/pack.zip",
    ] {
        put(root, path, b"data");
    }

    let inventory = scan_resources(root).unwrap();
    for kind in [
        ResourceKind::Mod,
        ResourceKind::ResourcePack,
        ResourceKind::ShaderPack,
        ResourceKind::DataPack,
        ResourceKind::Schematic,
        ResourceKind::World,
        ResourceKind::Screenshot,
    ] {
        let matching: Vec<_> = inventory
            .iter()
            .filter(|entry| entry.kind == kind)
            .cloned()
            .collect();
        assert_eq!(scan_kind(root, kind).unwrap(), matching, "{kind:?}");
    }
    assert_eq!(scan_kind(root, ResourceKind::DataPack).unwrap().len(), 3);
    assert_eq!(scan_kind(root, ResourceKind::World).unwrap().len(), 1);
}

#[test]
fn toggle_counterparts_keep_the_directory_and_extension_spelling() {
    for (kind, enabled_path, disabled_path) in [
        (ResourceKind::Mod, "mods/One.JAR", "mods/One.JAR.disabled"),
        (
            ResourceKind::DataPack,
            "saves/World/datapacks/pack.zip",
            "saves/World/datapacks/pack.zip.disabled",
        ),
        (
            ResourceKind::Schematic,
            "schematics/folder.disabled/house.nbt",
            "schematics/folder.disabled/house.nbt.disabled",
        ),
    ] {
        assert_eq!(
            toggle_state(kind, enabled_path),
            Some(ToggleState {
                enabled: true,
                counterpart: disabled_path.to_owned()
            }),
        );
        assert_eq!(
            toggle_state(kind, disabled_path),
            Some(ToggleState {
                enabled: false,
                counterpart: enabled_path.to_owned()
            }),
        );
    }
    assert_eq!(
        toggle_state(ResourceKind::Mod, "mods/One.JAR.disabled.disabled"),
        None,
    );
    assert_eq!(
        toggle_state(ResourceKind::Mod, "mods/notes.txt.disabled"),
        None
    );
    assert_eq!(toggle_state(ResourceKind::Mod, "mods/One.JAR/"), None);
    assert_eq!(
        toggle_state(ResourceKind::Screenshot, "screenshots/world.png"),
        None
    );
    assert_eq!(toggle_state(ResourceKind::World, "saves/World"), None);
}

#[test]
fn datapacks_inside_a_world_are_listed_beneath_it() {
    let temp = TempRoot::new();
    put(temp.path(), "saves/Overworld/level.dat", b"level");
    put(
        temp.path(),
        "saves/Overworld/datapacks/terrain.zip",
        b"datapack",
    );

    let inventory = inventory(temp.path());

    assert!(inventory.contains(&("saves/Overworld".to_owned(), ResourceKind::World, None)));
    assert!(inventory.contains(&(
        "saves/Overworld/datapacks/terrain.zip".to_owned(),
        ResourceKind::DataPack,
        Some(true)
    )));
}

#[cfg(unix)]
#[test]
fn archive_discovery_skips_linked_files_and_save_directories() {
    use std::os::unix::fs::symlink;

    let instance = TempRoot::new();
    let outside = TempRoot::new();
    put(instance.path(), "saves/Local/datapacks/local.zip", b"local");
    put(outside.path(), "datapacks/outside.zip", b"outside");
    symlink(outside.path(), instance.path().join("saves/Linked")).unwrap();
    for folder in [
        "resourcepacks",
        "shaderpacks",
        "datapacks",
        "saves/Local/datapacks",
    ] {
        let destination = instance.path().join(folder);
        fs::create_dir_all(&destination).unwrap();
        symlink(
            outside.path().join("datapacks/outside.zip"),
            destination.join("linked.zip"),
        )
        .unwrap();
    }

    let packs = scan_resources(instance.path()).unwrap();
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0].relative_path, "saves/Local/datapacks/local.zip");
}

#[cfg(unix)]
#[test]
fn an_unreadable_save_keeps_mods_and_other_data_packs_in_the_inventory() {
    use std::os::unix::fs::PermissionsExt;

    let instance = TempRoot::new();
    let root = instance.path();
    put(root, "mods/example.jar", b"mod");
    put(root, "datapacks/global.zip", b"global");
    put(root, "saves/Readable/datapacks/local.zip", b"local");
    put(root, "saves/Unreadable/datapacks/private.zip", b"private");
    let blocked = root.join("saves/Unreadable/datapacks");
    let original = fs::metadata(&blocked).unwrap().permissions();
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();
    let denied =
        fs::read_dir(&blocked).is_err_and(|err| err.kind() == std::io::ErrorKind::PermissionDenied);
    let resources = scan_resources(root);
    fs::set_permissions(&blocked, original).unwrap();
    let paths: Vec<_> = resources
        .unwrap()
        .into_iter()
        .map(|entry| entry.relative_path)
        .collect();

    assert!(paths.iter().any(|path| path == "mods/example.jar"));
    assert!(paths.iter().any(|path| path == "datapacks/global.zip"));
    assert!(
        paths
            .iter()
            .any(|path| path == "saves/Readable/datapacks/local.zip")
    );
    assert_eq!(
        paths
            .iter()
            .any(|path| path == "saves/Unreadable/datapacks/private.zip"),
        !denied
    );
}

#[test]
fn a_root_that_is_not_a_directory_is_refused() {
    let temp = TempRoot::new();
    put(temp.path(), "mods/sodium.jar", b"mod");

    let error = scan_resources(&temp.path().join("mods").join("sodium.jar")).expect_err("refused");

    assert_eq!(error.kind(), std::io::ErrorKind::NotADirectory);
}

#[test]
fn a_missing_root_is_an_error_rather_than_an_empty_inventory() {
    let temp = TempRoot::new();

    let error = scan_resources(&temp.path().join("absent")).expect_err("refused");

    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}
