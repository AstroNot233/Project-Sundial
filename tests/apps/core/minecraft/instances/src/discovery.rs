// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::io::Write;

use axlauncher_storage::{ManagedFile, VersionPath};

use super::*;
use crate::{LoaderKind, validate_root};

fn put(path: &Path, data: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn document(game: &GameDir, folder: &str, json: &str) {
    put(&game.version_path(folder, VersionPath::Document), json);
}

fn tree(temp: &tempfile::TempDir, name: &str) -> GameDir {
    let path = temp.path().join(name);
    fs::create_dir(&path).unwrap();
    GameDir::new(
        path,
        GameLayout::Minecraft {
            launcher_cache: (temp.path()).to_path_buf(),
        },
    )
}

#[test]
fn discovery_reads_inherited_and_flattened_versions_in_the_same_tree() {
    let temp = tempfile::tempdir().unwrap();
    let game = tree(&temp, "game");
    document(&game, "1.20.1", r#"{"id":"1.20.1"}"#);
    document(
        &game,
        "fabric",
        r#"{"id":"fabric","inheritsFrom":"1.20.1","clientVersion":"2.0","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.14"}]}"#,
    );
    document(
        &game,
        "flattened",
        r#"{"id":"flattened","clientVersion":"1.21.1","libraries":[{"name":"net.neoforged:neoforge:21.7.15"}]}"#,
    );
    let instances = discover(&game).unwrap();
    assert_eq!(
        instances.iter().map(Instance::folder).collect::<Vec<_>>(),
        ["1.20.1", "fabric", "flattened"]
    );
    let fabric = &instances[1];
    assert_eq!(fabric.game().minecraft(), Some("1.20.1"));
    assert_eq!(fabric.game().loader().unwrap().kind, LoaderKind::Fabric);
    assert_eq!(fabric.game().loader().unwrap().build, "0.16.14");
    assert_eq!(fabric.working_directory(&game), fabric.directory());
    assert_eq!(instances[2].game().minecraft(), Some("1.21.1"));
    assert!(
        instances
            .iter()
            .all(|instance| instance.issues().is_empty())
    );
    assert!(!ManagedFile::MinecraftLocks.path(game.root()).exists());
    assert!(
        !ManagedFile::MinecraftInstanceSettings
            .path(fabric.directory())
            .exists()
    );
}

#[test]
fn renamed_folders_use_their_own_jar_and_a_shared_instance_uses_the_root() {
    let temp = tempfile::tempdir().unwrap();
    let game = tree(&temp, "game");
    let renamed = game.versions().join("renamed");
    put(
        &renamed.join("original.json"),
        r#"{"id":"original","libraries":[{"name":"net.minecraftforge:forge:1.20.1-47.2.0"}]}"#,
    );
    put(
        &ManagedFile::MinecraftInstanceSettings.path(&renamed),
        br#"{"schema_version":1,"isolated":false}"#,
    );
    let jar = fs::File::create(game.version_path("renamed", VersionPath::ClientJar)).unwrap();
    let mut archive = zip::ZipWriter::new(jar);
    archive
        .start_file("version.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    archive.write_all(br#"{"id":"1.20.4"}"#).unwrap();
    drop(archive.finish().unwrap());
    let entries = discover(&game).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].folder(), "renamed");
    assert_eq!(entries[0].game().minecraft(), Some("1.20.4"));
    assert_eq!(entries[0].game().loader().unwrap().build, "47.2.0");
    assert_eq!(entries[0].working_directory(&game), game.root());
}

#[test]
fn split_forge_distributions_identify_the_build_from_fmlloader() {
    let temp = tempfile::tempdir().unwrap();
    let game = tree(&temp, "game");
    document(
        &game,
        "custom",
        r#"{"id":"custom","libraries":[{"name":"net.minecraftforge:fmlloader:1.20.1-47.4.28"}]}"#,
    );
    let entry = discover(&game).unwrap().remove(0);
    assert_eq!(entry.game().minecraft(), Some("1.20.1"));
    let loader = entry.game().loader().unwrap();
    assert_eq!(loader.kind, LoaderKind::Forge);
    assert_eq!(loader.build, "47.4.28");
}

#[test]
fn discovery_reports_broken_documents_and_never_rewrites_an_unknown_schema() {
    let temp = tempfile::tempdir().unwrap();
    let game = tree(&temp, "game");
    fs::create_dir_all(game.versions().join("empty")).unwrap();
    document(&game, "unparsable", "not JSON");
    document(&game, "unknown", r#"{"id":"unknown"}"#);
    let sidecar = ManagedFile::MinecraftInstanceSettings.path(&game.versions().join("unknown"));
    let original = br#"{"schema_version":9,"other":"keep me"}"#;
    put(&sidecar, original);
    let entries = discover(&game).unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries[0].issues()[0].contains("Unsupported sidecar schema 9"));
    assert!(entries[1].issues()[0].contains("cannot parse"));
    assert!(entries[0].settings().isolated());
    assert_eq!(fs::read(sidecar).unwrap(), original);
}

#[test]
fn two_roots_can_have_the_same_folder_and_report_unavailable_roots() {
    let temp = tempfile::tempdir().unwrap();
    let first = tree(&temp, "first");
    let second = tree(&temp, "second");
    for game in [&first, &second] {
        document(
            game,
            "same",
            r#"{"id":"same","libraries":[{"name":"net.neoforged:neoforge:21.1.200"}]}"#,
        );
    }
    let first_entries = discover(&first).unwrap();
    let second_entries = discover(&second).unwrap();
    assert_ne!(first_entries[0].directory(), second_entries[0].directory());
    assert_eq!(second_entries[0].game().minecraft(), Some("1.21.1"));
    let unavailable = GameDir::new(
        temp.path().join("missing"),
        GameLayout::Minecraft {
            launcher_cache: (temp.path()).to_path_buf(),
        },
    );
    assert_eq!(
        discover(&unavailable).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn registrations_may_be_empty_and_must_be_disjoint() {
    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path().join("workspace");
    let root = tree(&temp, "game");
    let nested = root.root().join("nested");
    fs::create_dir(&nested).unwrap();
    assert!(discover(&root).unwrap().is_empty());
    let canonical = validate_root(root.root(), &workspace, []).unwrap();
    assert!(validate_root(&nested, &workspace, [canonical.as_path()]).is_err());
    assert!(validate_root(temp.path(), &workspace, []).is_err());
    assert!(validate_root(root.root(), &root.root().join("workspace"), []).is_err());
}
