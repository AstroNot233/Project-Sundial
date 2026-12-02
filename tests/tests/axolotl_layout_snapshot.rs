// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use axlauncher_download_engine::Direct;
use axlauncher_install_runtime::{loader, vanilla};
use axlauncher_launch::Target;
use axlauncher_network_spi::{FetchError, Network};
use axlauncher_spi::{LoaderKind, LoaderProfile, ModLoader};
use axlauncher_storage::{AssetPath, DataDir, GameAccess, GameDir, ManagedFile, VersionPath};
use sha2::{Digest, Sha256};

const BASE: &str = "26.3";
const FORGE: &str = "26.3-forge-1";
const FABRIC: &str = "26.3-fabric-1";
const HASH: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const MANIFEST: &[u8] = br#"{"id":"26.3","downloads":{"client":{"sha1":"a9993e364706816aba3e25717850c26c9cd0d89d","size":3,"url":"https://example.invalid/client.jar"}}}"#;

#[tokio::test]
async fn axolotl_paths_and_placement_stay_stable() {
    let temp = tempfile::tempdir().expect("snapshot directory");
    let paths = temp.path();
    let data = DataDir::isolated(paths.join("data")).expect("launcher paths");
    let standalone = GameDir::new(paths.join("standalone"), GameLayout::Axolotl);
    let isolated = GameDir::new(
        ManagedFile::InstanceRuntime.path(&paths.join("profile")),
        GameLayout::Axolotl,
    );
    let trees = [
        ("shared", data.game()),
        ("standalone", &standalone),
        ("isolated", &isolated),
    ];
    let mut rows = Vec::new();
    for (name, game) in trees {
        tree_paths(&mut rows, name, game);
        record_locks(&mut rows, name, game);
    }
    record_placement(&mut rows, &standalone).await;
    rows.sort();
    assert_eq!(rows, expected_rows());
}

fn expected_rows() -> Vec<&'static str> {
    // GPUI already enables serde_json's insertion order in desktop builds.
    let preserves_order = serde_json::json!({"z": 0, "a": 0})
        .as_object()
        .is_some_and(|object| object.keys().next().is_some_and(|key| key == "z"));
    let desktop = include_str!("axolotl_layout_snapshot/forge-desktop.txt").trim_end();
    include_str!("axolotl_layout_snapshot/expected.txt")
        .lines()
        .map(|row| {
            if preserves_order && row.starts_with("forge-provider/document ") {
                return desktop;
            }
            row
        })
        .collect()
}

fn tree_paths(rows: &mut Vec<String>, name: &str, game: &GameDir) {
    let archive = Path::new("net/example/native/1/native-1.jar");
    let paths = [
        ("document", game.version_path(BASE, VersionPath::Document)),
        ("client", game.version_path(BASE, VersionPath::ClientJar)),
        ("natives", game.natives(BASE).expect("Axolotl natives path")),
        (
            "logging",
            game.version_path("client.xml", VersionPath::LogConfig),
        ),
        (
            "processor",
            game.version_path(BASE, VersionPath::ProcessorIncomplete),
        ),
        ("asset-index", game.asset_path(AssetPath::Index("sample"))),
        (
            "asset-virtual",
            game.asset_path(AssetPath::Virtual("sample")),
        ),
        (
            "asset-object",
            game.asset_object(HASH).expect("object path"),
        ),
        (
            "native-archive-cached",
            game.native_classifier_archive(archive, Some(HASH)),
        ),
        (
            "native-archive-invalid",
            game.native_classifier_archive(archive, Some("invalid")),
        ),
        (
            "native-archive-maven",
            game.native_classifier_archive(archive, None),
        ),
        (
            "resources",
            game.asset_path(AssetPath::Resources(Path::new("instance"))),
        ),
    ];
    for (label, path) in paths {
        rows.push(format!("{name}/{label} {}", relative(game.root(), &path)));
    }
}

fn record_locks(rows: &mut Vec<String>, name: &str, game: &GameDir) {
    for access in [
        GameAccess::Install,
        GameAccess::Launch,
        GameAccess::ExtractNatives(BASE),
    ] {
        drop(game.lock(access).expect("game tree lock"));
    }
    for file in files(game.root()) {
        record_file(rows, name, game.root(), &file);
    }
}

async fn record_placement(rows: &mut Vec<String>, game: &GameDir) {
    let installed = vanilla::install(
        &Fixture,
        &Direct(&Fixture),
        game,
        BASE,
        &Target::host(),
        1,
        |_| {},
    )
    .await
    .expect("vanilla installation");
    assert!(installed.is_complete());
    let fabric = LoaderProfile {
        installer_recipe: None,
        version_id: FABRIC.into(),
        document: br#"{"id":"fabric","inheritsFrom":"26.3","mainClass":"net.example.Fabric"}"#
            .to_vec(),
        files: Vec::new(),
    };
    let provider = axlauncher_loader::provider(Fixture, LoaderKind::Forge).expect("Forge provider");
    let forge = provider
        .installer_profile(&forge_installer(), BASE)
        .expect("Forge installer");
    assert_eq!(forge.version_id, FORGE);
    rows.push(format!(
        "forge-provider/document {}",
        fingerprint(&loader::axolotl_document(&forge).expect("Axolotl Forge document"))
    ));
    for file in &forge.files {
        rows.push(format!(
            "forge-provider/{} {}",
            file.path,
            fingerprint(&file.bytes)
        ));
    }
    loader::place(game, &fabric).expect("place Fabric");
    loader::place(game, &forge).expect("place Forge");
    let marker = axlauncher_storage::processor_marker::ProcessorMarker::for_version(game, FORGE);
    marker.begin().expect("start processors");
    for file in files(game.root())
        .into_iter()
        .filter(|file| file.extension().is_none_or(|ext| ext != "lock"))
    {
        record_file(rows, "placement", game.root(), &file);
    }
    marker.complete().expect("finish processors");
}

fn forge_installer() -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let documents = [
        ("install_profile.json", include_bytes!("axolotl_layout_snapshot/forge-recipe.json").as_slice()),
        ("version.json", br#"{"id":"26.3-forge-1","inheritsFrom":"26.3","mainClass":"net.example.Forge","libraries":[]}"#),
        ("data/client.lzma", b"patch"),
        ("maven/net/example/tool/1/tool-1.jar", b"tool"),
    ];
    for (name, bytes) in documents {
        archive.start_file(name, options).expect("zip entry");
        archive.write_all(bytes).expect("zip bytes");
    }
    archive.finish().expect("installer archive").into_inner()
}

fn files(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .expect("snapshot tree")
        .flat_map(|entry| {
            let entry = entry.expect("tree entry");
            if entry.file_type().expect("tree entry type").is_dir() {
                return files(&entry.path());
            }
            vec![entry.path()]
        })
        .collect()
}

fn record_file(rows: &mut Vec<String>, scope: &str, root: &Path, path: &Path) {
    let bytes = fs::read(path).expect("read snapshot file");
    rows.push(format!(
        "{scope}/{} {}",
        relative(root, path),
        fingerprint(&bytes)
    ));
}

fn fingerprint(bytes: &[u8]) -> String {
    let mut hash = String::new();
    for byte in Sha256::digest(bytes) {
        use std::fmt::Write as _;
        write!(hash, "{byte:02x}").expect("hex digest");
    }
    format!("{} {hash}", bytes.len())
}

fn relative(root: &Path, path: &Path) -> String {
    let parent = root
        .ancestors()
        .find(|parent| path.starts_with(parent))
        .expect("same drive");
    let levels = root
        .strip_prefix(parent)
        .expect("root base")
        .components()
        .count();
    let tail = path
        .strip_prefix(parent)
        .expect("path base")
        .to_string_lossy()
        .replace('\\', "/");
    format!("{}{tail}", "../".repeat(levels))
}

#[derive(Clone, Copy)]
struct Fixture;

impl Network for Fixture {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let bytes = match url {
            "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json" => {
                br#"{"latest":{"release":"26.3"},"versions":[{"id":"26.3","type":"release","releaseTime":"2026-10-14T11:00:00+00:00","url":"https://example.invalid/version.json","sha1":"6743ed617811a86c4ff82406158679f9a752d624"}]}"#
                    .as_slice()
            }
            "https://example.invalid/version.json" => MANIFEST,
            "https://example.invalid/client.jar" => b"abc",
            _ => return Err(FetchError::Fatal(format!("unexpected fixture URL {url}"))),
        };
        Ok(bytes.to_vec())
    }
}
