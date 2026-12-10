// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use axlauncher_download_spi::{DownloadFailure, DownloadJob, ExtraDigest, FileDownloader};
use axlauncher_install::loader::check_instance_files;
use axlauncher_launch::{GameLanguage, LaunchRequest, Target, chain, flow};
use axlauncher_network_spi::{FetchError, Network};
use axlauncher_spi::game::Launcher;
use axlauncher_spi::game::{LaunchCommand, LaunchError};
use axlauncher_spi::{Java, JavaMode};
use axlauncher_storage::{AssetPath, GameDir, ManagedFile, VersionPath};
use serde_json::json;

const NAME: &str = "pack";
const BASE: &str = "1.20.1";

#[tokio::test]
async fn existing_fabric_and_flattened_forge_launch_from_their_minecraft_roots() {
    let temp = tempfile::tempdir().unwrap();
    let fabric = fixture(&temp, "fabric", "net.fabricmc:fabric-loader:0.16.14", true);
    let forge = fixture(
        &temp,
        "forge",
        "net.minecraftforge:forge:1.20.1-47.4.28",
        false,
    );
    let offline = Offline::default();
    let fabric_command = launch(&fabric, &offline).await;
    let forge_command = launch(&forge, &offline).await;
    assert_ne!(
        fabric_command.working_directory,
        forge_command.working_directory
    );
    assert_ne!(fabric_command.args, forge_command.args);
    assert_eq!(offline.0.load(Ordering::Relaxed), 0);
    assert!(!temp.path().join("meta").exists());
    assert!(!forge.versions().join(BASE).exists());
}

async fn launch(game: &GameDir, offline: &Offline) -> LaunchCommand {
    let request = request(game);
    let target = Target::host();
    check_instance_files(game, &request.instance_directory, NAME, &target).unwrap();
    let version = chain::load_resolved(game, NAME).unwrap();
    let prepared =
        axlauncher_install_runtime::prepare::prepare(offline, offline, game, &version, &target, 1)
            .await
            .unwrap();
    assert!(prepared.is_complete());
    let outcome = flow::launch(&LocalJava, &RecordingLauncher, request.clone())
        .await
        .unwrap();
    let command = outcome.command;
    assert_eq!(command.working_directory, request.instance_directory);
    assert!(
        command
            .args
            .windows(2)
            .any(|args| args == ["--version", NAME])
    );
    assert!(
        command
            .args
            .iter()
            .any(|arg| arg == &format!("-Dfirst={}", game.libraries().display()))
    );
    assert!(
        command
            .args
            .iter()
            .any(|arg| arg == &format!("-Dsecond={}", game.libraries().display()))
    );
    assert!(command.args.iter().any(|arg| arg
        == &format!(
        "-Dlog={}", game.version_path("client.xml", VersionPath::LogConfig).display()
    )));
    assert!(command.args.iter().any(|arg| {
        arg == &request
            .instance_directory
            .join("resources")
            .display()
            .to_string()
    }));
    let options =
        fs::read_to_string(ManagedFile::InstanceOptions.path(&request.instance_directory)).unwrap();
    assert!(options.contains("lang:ja_jp"));
    command
}

#[test]
fn missing_name_only_libraries_block_minecraft_readiness() {
    let temp = tempfile::tempdir().unwrap();
    let coordinate = "net.minecraftforge:forge:1.20.1-47.4.28";
    let game = fixture(&temp, "forge", coordinate, false);
    let library = game
        .libraries()
        .join(axlauncher_launch::version::maven_path(coordinate).unwrap());
    fs::remove_file(&library).unwrap();
    let request = request(&game);
    let error = check_instance_files(&game, &request.instance_directory, NAME, &Target::host())
        .unwrap_err();
    assert!(error.contains(&library.display().to_string()), "{error}");
    assert!(matches!(
        flow::preview(&LocalJava, &request),
        Err(flow::FlowError::Plan { source: axlauncher_launch::plan::PlanError::NoLibrary { path } })
            if path == library
    ));
}

fn fixture(temp: &tempfile::TempDir, root: &str, coordinate: &str, inherited: bool) -> GameDir {
    let game = GameDir::new(
        temp.path().join(root),
        GameLayout::Minecraft {
            launcher_cache: (temp.path()).to_path_buf(),
        },
    );
    let mut document = json!({
        "id":"renamed-document",
        "clientVersion":BASE,
        "releaseTime":"2023-06-12T13:25:00Z",
        "mainClass":"fixture.Main",
        "libraries":[{"name":coordinate}],
        "logging":{"client":{"argument":"-Dlog=${path}","file":{"id":"client.xml"}}},
        "assetIndex":{"id":"fixture"},
        "arguments":{
            "game":["--version","${version_name}","--assetsDir","${game_assets}"],
            "jvm":["-Dfirst=${library_directory}","-Dsecond=${libraries_directory}","-cp","${classpath}"]
        }
    });
    let jar = if inherited {
        document["inheritsFrom"] = json!(BASE);
        put(
            &game.version_path(BASE, VersionPath::Document),
            br#"{"id":"1.20.1"}"#,
        );
        BASE
    } else {
        NAME
    };
    let alternate = game.versions().join(NAME).join("renamed-document.json");
    put(&alternate, &serde_json::to_vec(&document).unwrap());
    put(
        &game.version_path(jar, VersionPath::ClientJar),
        b"fixture jar",
    );
    put(
        &game.version_path("client.xml", VersionPath::LogConfig),
        b"fixture config",
    );
    put(
        &game.asset_path(AssetPath::Index("fixture")),
        br#"{"objects":{},"map_to_resources":true}"#,
    );
    let maven = axlauncher_launch::version::maven_path(coordinate).unwrap();
    put(&game.libraries().join(maven), b"fixture library");
    game
}

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn request(game: &GameDir) -> LaunchRequest {
    LaunchRequest {
        game_marker: None,
        game_root: game.clone(),
        instance_directory: game.versions().join(NAME),
        version_id: NAME.to_owned(),
        java_preference: None,
        player_name: "Fixture".into(),
        game_language: Some(GameLanguage::new(BASE, "ja_jp")),
        heap: None,
    }
}

struct LocalJava;

impl Java for LocalJava {
    fn executable(&self, _: JavaMode) -> Option<PathBuf> {
        Some("java".into())
    }
    fn executable_for(&self, _: u32, mode: JavaMode) -> Option<PathBuf> {
        self.executable(mode)
    }
    fn executable_at(&self, _: &Path, _: Option<u32>, mode: JavaMode) -> Option<PathBuf> {
        self.executable(mode)
    }
}

struct RecordingLauncher;

impl Launcher for RecordingLauncher {
    async fn launch(
        &self,
        _: axlauncher_spi::game::GameLaunch<'_>,
    ) -> Result<axlauncher_spi::game::GameRun, LaunchError> {
        Ok(axlauncher_spi::game::GameRun {
            termination: axlauncher_spi::game::GameTermination::Exited,
            exit: axlauncher_spi::game::ExitStatusFacts {
                code: Some(0),
                signal: None,
            },
            ready: true,
            console_log: PathBuf::new(),
            artifacts: None,
        })
    }
}

#[derive(Default)]
struct Offline(AtomicUsize);

impl Network for Offline {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Err(FetchError::Fatal(format!("unexpected request for {url}")))
    }
}

impl FileDownloader for Offline {
    async fn download(
        &self,
        _: DownloadJob<'_>,
        _: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Err("unexpected file download".into())
    }
}
