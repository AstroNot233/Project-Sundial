// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Manifest shapes the writer produces and this launcher reads back.

use super::*;

#[test]
fn the_modrinth_manifest_lists_catalog_files_and_bundles_the_rest() {
    let (_temporary, mut source) = fixture(&["mods/a.jar", "mods/b.jar", "config/x.txt"]);
    let pack = pack(
        Some((LoaderKind::Fabric, "0.17.0".into())),
        vec![
            file("mods/a.jar", false, Some(listed(true, None))),
            file("mods/b.jar", false, None),
            file("config/x.txt", false, None),
        ],
    );
    let bytes = write_bytes(&pack, ExportFormat::Modrinth, &mut source);
    let index = manifest(&bytes, "modrinth.index.json");
    assert_eq!(index["formatVersion"], 1);
    assert_eq!(index["game"], "minecraft");
    assert_eq!(index["name"], "Example");
    assert_eq!(index["versionId"], "1.0.0");
    assert_eq!(index["dependencies"]["minecraft"], "1.20.1");
    assert_eq!(index["dependencies"]["fabric-loader"], "0.17.0");
    let files = index["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["path"], "mods/a.jar");
    assert_eq!(files[0]["hashes"]["sha1"], SHA1);
    assert_eq!(files[0]["fileSize"], 3);
    assert_eq!(
        files[0]["downloads"][0],
        "https://cdn.modrinth.com/data/project/versions/version/mod.jar"
    );
    let names = entries(&bytes);
    assert!(names.contains(&"overrides/mods/b.jar".to_owned()));
    assert!(names.contains(&"overrides/config/x.txt".to_owned()));
    assert_eq!(names.last().unwrap(), "modrinth.index.json");
}

#[test]
fn a_written_modrinth_pack_is_read_back_by_the_plugin() {
    let (temporary, mut source) = fixture(&["mods/a.jar", "mods/b.jar", "config/x.txt"]);
    let pack = pack(
        Some((LoaderKind::Quilt, "0.24.0".into())),
        vec![
            file("mods/a.jar", false, Some(listed(true, None))),
            file("mods/b.jar", false, None),
            file("config/x.txt", false, None),
        ],
    );
    let bytes = write_bytes(&pack, ExportFormat::Modrinth, &mut source);
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.source(), PackSource::Modrinth);
    assert_eq!(inspected.name(), "Example");
    assert_eq!(inspected.version(), "1.0.0");
    assert_eq!(inspected.game().minecraft(), "1.20.1");
    assert_eq!(
        inspected.game().loader(),
        Some((LoaderKind::Quilt, "0.24.0"))
    );
    assert_eq!(inspected.bundled_count(), 2);
}

#[test]
fn a_disabled_catalog_file_is_listed_under_its_disabled_name() {
    let (temporary, mut source) = fixture(&["mods/c.jar.disabled"]);
    let pack = pack(
        Some((LoaderKind::Fabric, "0.17.0".into())),
        vec![file("mods/c.jar", true, Some(listed(true, None)))],
    );
    let bytes = write_bytes(&pack, ExportFormat::Modrinth, &mut source);
    let index = manifest(&bytes, "modrinth.index.json");
    assert_eq!(index["files"][0]["path"], "mods/c.jar.disabled");
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.bundled_count(), 0);
    assert_eq!(inspected.required_count(), 1);
}

#[test]
fn the_curseforge_manifest_marks_disabled_listed_files_optional() {
    let (temporary, mut source) = fixture(&["mods/x.jar", "mods/y.jar.disabled", "mods/z.jar"]);
    let pack = pack(
        Some((LoaderKind::Forge, "47.4.0".into())),
        vec![
            file("mods/x.jar", false, Some(listed(false, Some((2, 3))))),
            file("mods/y.jar", true, Some(listed(false, Some((4, 5))))),
            file("mods/z.jar", false, None),
        ],
    );
    let bytes = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let manifest = manifest(&bytes, "manifest.json");
    assert_eq!(manifest["manifestType"], "minecraftModpack");
    assert_eq!(manifest["manifestVersion"], 1);
    assert_eq!(manifest["overrides"], "overrides");
    assert_eq!(manifest["minecraft"]["version"], "1.20.1");
    assert_eq!(manifest["minecraft"]["modLoaders"][0]["id"], "forge-47.4.0");
    assert_eq!(manifest["minecraft"]["modLoaders"][0]["primary"], true);
    assert_eq!(manifest["files"][0]["projectID"], 2);
    assert_eq!(manifest["files"][0]["fileID"], 3);
    assert_eq!(manifest["files"][0]["required"], true);
    assert_eq!(manifest["files"][1]["required"], false);
    let names = entries(&bytes);
    assert!(names.contains(&"overrides/mods/z.jar".to_owned()));
    assert_eq!(names.last().unwrap(), "manifest.json");
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.source(), PackSource::CurseForge);
    assert_eq!(inspected.required_count(), 1);
    assert_eq!(inspected.bundled_count(), 1);
    assert_eq!(inspected.optional_files().len(), 1);
}

#[test]
fn each_format_lists_only_its_own_catalog_reference() {
    let (_temporary, mut source) = fixture(&["mods/a.jar", "mods/b.jar"]);
    let pack = pack(
        None,
        vec![
            file("mods/a.jar", false, Some(listed(true, None))),
            file("mods/b.jar", false, Some(listed(false, Some((6, 7))))),
        ],
    );
    let modrinth = write_bytes(&pack, ExportFormat::Modrinth, &mut source);
    let index = manifest(&modrinth, "modrinth.index.json");
    assert_eq!(index["files"].as_array().unwrap().len(), 1);
    assert!(entries(&modrinth).contains(&"overrides/mods/b.jar".to_owned()));
    let curseforge = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let forge = manifest(&curseforge, "manifest.json");
    assert_eq!(forge["files"].as_array().unwrap().len(), 1);
    assert_eq!(forge["files"][0]["projectID"], 6);
    assert!(entries(&curseforge).contains(&"overrides/mods/a.jar".to_owned()));
}
