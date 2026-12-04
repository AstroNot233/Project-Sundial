// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{fs, io::Write, path::Path};

use axlauncher_storage::{GameLayout, VersionPath};

use super::*;

#[test]
fn readiness_uses_the_retained_forge_installer_and_names_missing_outputs() {
    let temp = tempfile::tempdir().unwrap();
    let game = GameDir::new(
        temp.path(),
        GameLayout::Minecraft {
            launcher_cache: temp.path().to_owned(),
        },
    );
    let check = ProcessorCheck {
        minecraft: "1.20.1".into(),
        kind: LoaderKind::Forge,
        build: "47.4.28".into(),
    };
    let folder = "custom";
    let document = game.version_path(folder, VersionPath::Document);
    put(&document, br#"{"id":"custom","clientVersion":"1.20.1"}"#);
    assert!(check.verify(&game, folder).is_ok());
    let candidates =
        axlauncher_loader::installer_candidates(check.kind, &check.minecraft, &check.build);
    let installer = game.libraries().join(&candidates[0].path);
    installer_fixture(&installer);
    let path = game
        .libraries()
        .join(axlauncher_launch::version::maven_path("net.test:patched:1").unwrap());
    put(&path, b"generated jar");
    check.verify(&game, folder).unwrap();
    fs::remove_file(&path).unwrap();
    let error = check.verify(&game, folder).unwrap_err();
    assert!(error.contains(&path.display().to_string()), "{error}");
    put(&path, b"regenerated jar");
    check.verify(&game, folder).unwrap();
}

fn installer_fixture(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut jar = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let profile = br#"{"minecraft":"1.20.1","json":"version.json","processors":[
        {"jar":"net.test:tool:1","args":[],"outputs":{"[net.test:patched:1]":""}}
    ]}"#;
    for (name, json) in [
        (
            "version.json",
            br#"{"id":"1.20.1-forge-47.4.28","inheritsFrom":"1.20.1"}"#.as_slice(),
        ),
        ("install_profile.json", profile.as_slice()),
    ] {
        jar.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        jar.write_all(json).unwrap();
    }
    jar.finish().unwrap();
}

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}
