// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use axlauncher_install::loader;
use axlauncher_launch::{Target, plan};
use axlauncher_state::profile::{Game, Profile, StagedProfile, discover};
use axlauncher_storage::{ManagedFile, write_atomic};
use serde_json::json;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

use super::*;

fn jar(value: &str) -> Vec<u8> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    archive
        .start_file("example/Game.class", SimpleFileOptions::default())
        .unwrap();
    archive.write_all(value.as_bytes()).unwrap();
    archive.finish().unwrap().into_inner()
}

fn export(path: &Path, replacement: bool) {
    let mut archive = ZipWriter::new(File::create(path).unwrap());
    let manifest = json!({"formatVersion":1,"components":[
        {"uid":"net.minecraft","version":"1.20.1"}, {"uid":"example.original"}, {"uid":"example.final"}
    ]});
    let mut first = json!({"uid":"example.original","mainClass":"example.First",
        "libraries":[{"name":"example:library:1","MMC-hint":"local"}],
        "jarMods":[{"name":"example:first:1","MMC-hint":"local"}],
        "requires":[{"uid":"net.minecraft","equals":"1.20.1"}]
    });
    if replacement {
        first["mainJar"] = json!({"name":"example:replacement:1","MMC-hint":"local"});
    }
    let second = json!({"uid":"example.final","mainClass":"example.Game",
        "jarMods":[{"name":"example:second:1","MMC-hint":"local"}]
    });
    let entries = [
        ("instance.cfg", b"name=Custom fixture".to_vec()),
        ("mmc-pack.json", manifest.to_string().into_bytes()),
        (
            "patches/example.original.json",
            first.to_string().into_bytes(),
        ),
        (
            "patches/example.final.json",
            second.to_string().into_bytes(),
        ),
        ("libraries/replacement-1.jar", jar("main")),
        ("libraries/library-1.jar", jar("library")),
        ("jarmods/first-1.jar", jar("first")),
        ("jarmods/second-1.jar", jar("second")),
    ];
    for (name, bytes) in entries {
        archive
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        archive.write_all(&bytes).unwrap();
    }
    archive.finish().unwrap();
}

#[test]
fn active_patches_produce_an_isolated_client_and_local_classpath_from_a_real_zip() {
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("pack.zip");
    export(&path, true);
    let instances = temporary.path().join("profiles");
    let staging = StagedProfile::new(&instances).unwrap();
    let game = GameDir::new(
        ManagedFile::InstanceRuntime.path(staging.directory()),
        GameLayout::Axolotl,
    );
    let root = game.root();
    fs::create_dir(root).unwrap();
    let mut export = MultiMcExport::open(&path).unwrap();
    assert_eq!(export.base_game().unwrap().minecraft(), "1.20.1");
    let patches = read(&mut export).unwrap();
    let mut version: Version =
        serde_json::from_value(json!({"id":"axolotl-converted","jar":"1.20.1"})).unwrap();
    let data = DataDir::isolated(temporary.path()).unwrap();
    apply(patches, &mut export, &data, &game, &mut version).unwrap();
    assert_eq!(version.jar_id(), version.id);
    assert_eq!(version.main_class, "example.Game");
    assert_eq!(version.libraries[0].name, "example:library:1");
    assert!(
        root.join("libraries/example/library/1/library-1.jar")
            .is_file()
    );
    let client = root.join("versions/axolotl-converted/axolotl-converted.jar");
    let mut archive = ZipArchive::new(File::open(client).unwrap()).unwrap();
    let mut value = String::new();
    archive
        .by_name("example/Game.class")
        .unwrap()
        .read_to_string(&mut value)
        .unwrap();
    assert_eq!(value, "second");
    assert!(!root.join("versions/1.20.1/1.20.1.jar").exists());
    drop(archive);
    assert!(discover(&instances).instances.is_empty());

    let (directory, root) = publish(staging, &version);
    assert_eq!(discover(&instances).instances.len(), 1);
    assert_launch_layout(&directory, &root, &version);
}

#[test]
fn vanilla_jar_mods_use_the_stock_jar_after_the_profile_is_renamed() {
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("pack.zip");
    export(&path, false);
    let root = temporary.path();
    let stock = root.join("versions/1.20.1/1.20.1.jar");
    fs::create_dir_all(stock.parent().unwrap()).unwrap();
    fs::write(&stock, jar("vanilla")).unwrap();
    let mut export = MultiMcExport::open(&path).unwrap();
    let patches = read(&mut export).unwrap();
    let mut version: Version = serde_json::from_value(json!({"id":"1.20.1"})).unwrap();
    crate::set_converted_id(&mut version).unwrap();
    assert_eq!(version.jar_id(), "1.20.1");
    let data = DataDir::isolated(root).unwrap();
    apply(
        patches,
        &mut export,
        &data,
        &GameDir::new(root, GameLayout::Axolotl),
        &mut version,
    )
    .unwrap();
    let client = root.join("versions/axolotl-converted/axolotl-converted.jar");
    let mut archive = ZipArchive::new(File::open(client).unwrap()).unwrap();
    let mut value = String::new();
    archive
        .by_name("example/Game.class")
        .unwrap()
        .read_to_string(&mut value)
        .unwrap();
    assert_eq!(value, "second");
    assert!(stock.is_file());
}

fn publish(staging: StagedProfile, version: &Version) -> (PathBuf, PathBuf) {
    let game = GameDir::new(
        ManagedFile::InstanceRuntime.path(staging.directory()),
        GameLayout::Axolotl,
    );
    write_atomic(
        &game.version_path(&version.id, axlauncher_storage::VersionPath::Document),
        &serde_json::to_vec(version).unwrap(),
    )
    .unwrap();
    let profile = Profile::new(
        "Converted",
        Some(Game::new("1.20.1").with_isolated_runtime()),
    );
    let directory = staging
        .publish_installed(profile, &version.id, None)
        .unwrap();
    let game = GameDir::new(
        ManagedFile::InstanceRuntime.path(&directory),
        GameLayout::Axolotl,
    );
    loader::check_files(&game, &version.id, &Target::host()).unwrap();
    (directory, game.root().to_path_buf())
}

fn assert_launch_layout(directory: &Path, root: &Path, version: &Version) {
    let layout = plan::Layout {
        game_root: GameDir::new(root, GameLayout::Axolotl),
        game_directory: directory.into(),
        natives_directory: root.join("natives"),
        launcher_name: "Axolotl".into(),
        launcher_version: "test".into(),
        version_name: None,
        game_marker: None,
        java_major: None,
    };
    let command = plan::build(
        Path::new("java"),
        version,
        &layout,
        &plan::Session::offline("Player"),
        &Target::host(),
        None,
    )
    .unwrap();
    let library = root
        .join("libraries/example/library/1/library-1.jar")
        .to_string_lossy()
        .replace('\\', "/");
    assert!(
        command
            .args
            .iter()
            .any(|arg| arg.replace('\\', "/").contains(&library))
    );
    assert_eq!(command.working_directory, directory);
}
