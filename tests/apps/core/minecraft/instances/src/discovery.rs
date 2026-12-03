// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::io::Write;

use axlauncher_storage::{ManagedFile, VersionPath};

use super::*;
use crate::{LoaderKind, validate_root, validate_workspace};

fn put(path: &Path, data: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn document(game: &GameDir, folder: &str, json: &str) {
    put(&game.version_path(folder, VersionPath::Document), json);
}

fn instances(game: &GameDir) -> Vec<Instance> {
    let (instances, issues) = discover(game).unwrap().into_parts();
    assert!(issues.is_empty(), "{issues:?}");
    instances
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
    let instances = instances(&game);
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
    let entries = instances(&game);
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
    let entry = instances(&game).remove(0);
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
    let entries = instances(&game);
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
    let first_entries = instances(&first);
    let second_entries = instances(&second);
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
    assert!(instances(&root).is_empty());
    let canonical = validate_root(root.root(), &workspace, []).unwrap();
    assert!(validate_root(&nested, &workspace, [canonical.as_path()]).is_err());
    assert!(validate_root(temp.path(), &workspace, []).is_err());
    assert!(validate_root(root.root(), &root.root().join("workspace"), []).is_err());
}

#[test]
fn an_unresolved_parent_component_cannot_hide_workspace_overlap() {
    let temp = tempfile::tempdir().unwrap();
    let root = tree(&temp, "registered");
    let canonical = axlauncher_storage::canonical_game_path(root.root()).unwrap();
    let workspace = temp.path().join("missing/../registered/workspace");

    let workspace_error = validate_workspace(&workspace, [canonical.as_path()]).unwrap_err();
    let root_error = validate_root(root.root(), &workspace, []).unwrap_err();
    assert_eq!(workspace_error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(root_error.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn entry_errors_leave_the_rest_of_the_root_visible() {
    let temp = tempfile::tempdir().unwrap();
    let game = tree(&temp, "game");
    document(&game, "removed", r#"{"id":"removed"}"#);
    document(&game, "healthy", r#"{"id":"healthy"}"#);
    let mut entries = fs::read_dir(game.versions())
        .unwrap()
        .collect::<io::Result<Vec<_>>>()
        .unwrap();
    entries.sort_by_key(|entry| entry.file_name() != "removed");
    let removed = game.versions().join("removed");
    fs::remove_file(game.version_path("removed", VersionPath::Document)).unwrap();
    fs::remove_dir(removed).unwrap();

    let unreadable = io::Error::new(io::ErrorKind::PermissionDenied, "inaccessible entry");
    let (rows, issues) = scan_entries(
        &game,
        [Err(unreadable)]
            .into_iter()
            .chain(entries.into_iter().map(Ok)),
    )
    .into_parts();
    assert_eq!(
        rows.iter().map(Instance::folder).collect::<Vec<_>>(),
        ["healthy"]
    );
    assert_eq!(issues.len(), 1);
    assert!(issues[0].contains("inaccessible entry"));
}

#[cfg(any(unix, windows))]
#[test]
fn discovery_ignores_live_and_dangling_directory_links() {
    let temp = tempfile::tempdir().unwrap();
    let game = tree(&temp, "game");
    document(&game, "healthy", r#"{"id":"healthy"}"#);
    let external = temp.path().join("external");
    put(&external.join("live.json"), r#"{"id":"live"}"#);
    let missing = temp.path().join("missing");
    fs::create_dir(&missing).unwrap();
    link_directory(&game.versions().join("live"), &external);
    link_directory(&game.versions().join("dangling"), &missing);
    fs::remove_dir(missing).unwrap();

    assert_eq!(
        instances(&game)
            .iter()
            .map(Instance::folder)
            .collect::<Vec<_>>(),
        ["healthy"]
    );
}

#[cfg(unix)]
fn link_directory(link: &Path, target: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(windows)]
fn link_directory(link: &Path, target: &Path) {
    let output = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
