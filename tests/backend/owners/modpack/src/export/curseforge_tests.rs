// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Which files a CurseForge manifest can list and which it must bundle.

use super::*;

#[test]
fn a_curseforge_entry_is_bundled_when_its_path_cannot_be_expressed() {
    let (temporary, mut source) = fixture(&["mods/nested/x.jar"]);
    let pack = pack(
        None,
        vec![file(
            "mods/nested/x.jar",
            false,
            Some(listed(false, Some((7, 8)))),
        )],
    );
    let bytes = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let manifest = manifest(&bytes, "manifest.json");
    assert!(manifest["files"].as_array().unwrap().is_empty());
    assert!(entries(&bytes).contains(&"overrides/mods/nested/x.jar".to_owned()));
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.bundled_count(), 1);
}

#[test]
fn a_repeated_curseforge_id_is_bundled_instead_of_repeated() {
    let (temporary, mut source) = fixture(&["mods/a.jar", "mods/b.jar"]);
    let pack = pack(
        None,
        vec![
            file("mods/a.jar", false, Some(listed(false, Some((9, 10))))),
            file("mods/b.jar", false, Some(listed(false, Some((9, 10))))),
        ],
    );
    let bytes = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let manifest = manifest(&bytes, "manifest.json");
    assert_eq!(manifest["files"].as_array().unwrap().len(), 1);
    assert!(entries(&bytes).contains(&"overrides/mods/b.jar".to_owned()));
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.bundled_count(), 1);
}

#[test]
fn a_vanilla_curseforge_pack_writes_no_loader_entry() {
    let (temporary, mut source) = fixture(&["mods/a.jar"]);
    let pack = pack(
        None,
        vec![file("mods/a.jar", false, Some(listed(false, Some((1, 2)))))],
    );
    let bytes = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let manifest = manifest(&bytes, "manifest.json");
    assert!(
        manifest["minecraft"]["modLoaders"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.game().loader(), None);
}

#[test]
fn a_curseforge_entry_outside_a_content_folder_is_bundled() {
    let (temporary, mut source) = fixture(&["config/a.jar"]);
    let pack = pack(
        None,
        vec![file(
            "config/a.jar",
            false,
            Some(listed(false, Some((1, 2)))),
        )],
    );
    let bytes = write_bytes(&pack, ExportFormat::CurseForge, &mut source);
    let manifest = manifest(&bytes, "manifest.json");
    assert!(manifest["files"].as_array().unwrap().is_empty());
    assert!(entries(&bytes).contains(&"overrides/config/a.jar".to_owned()));
    let inspected = ModpackPlugin::builtin()
        .inspect(&stored(temporary.path(), &bytes))
        .unwrap();
    assert_eq!(inspected.bundled_count(), 1);
}
