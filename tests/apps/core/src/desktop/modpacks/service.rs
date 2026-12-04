// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use axlauncher_event::{
    CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, EventScope, PostHook,
    Registration,
};
use axlauncher_loader as loader;
use axlauncher_modpack::{ModpackPlugin, PlanOptions};
use axlauncher_network_spi::{FetchError, Network};
use axlauncher_spi::{LoaderKind, LoaderRequest, LoaderResolution, ModLoader};
use axlauncher_state::profile::{Game, ProfileFolderName};
use axlauncher_storage::{DataDir, DataPath};

use super::acquisition::StagedPack;
use super::install::install_pending;
use super::observation::Attempt;
use super::state::{Completed, InstallInputs, PendingInstall, RunContext};
use super::*;
use crate::desktop::events::{DesktopEvents, DesktopLifecycle};
use crate::desktop::settings::SettingsSnapshot;

const MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged/forge";
const COORDINATE: &str = "1.20.1-47.1.5";
const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

struct PublishedBuild;

impl Network for PublishedBuild {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        if url == format!("{MAVEN}/maven-metadata.xml") {
            return Ok(format!(
                "<metadata><versioning><versions><version>{COORDINATE}</version></versions></versioning></metadata>"
            )
            .into_bytes());
        }
        assert_eq!(
            url,
            format!("{MAVEN}/{COORDINATE}/forge-{COORDINATE}-installer.jar.sha1")
        );
        Ok(SHA1.as_bytes().to_vec())
    }
}

fn curseforge_pack(path: &Path, build: &str) {
    let mut writer = zip::ZipWriter::new(File::create(path).unwrap());
    writer
        .start_file("manifest.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    write!(
        writer,
        r#"{{
            "name": "Version fixture", "manifestType": "minecraftModpack", "manifestVersion": 1,
            "minecraft": {{"version": "1.20.1", "modLoaders": [{{"id": "neoforge-{build}", "primary": true}}]}}
        }}"#
    )
    .unwrap();
    writer.finish().unwrap();
}

fn modrinth_pack(path: &Path, body: &str) {
    let mut writer = zip::ZipWriter::new(File::create(path).unwrap());
    writer
        .start_file(
            "modrinth.index.json",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
    writer.write_all(body.as_bytes()).unwrap();
    writer.finish().unwrap();
}

#[test]
fn an_imported_neoforge_build_requests_the_same_artifact_as_the_picker() {
    let temp = tempfile::tempdir().unwrap();
    let provider = loader::provider(PublishedBuild, LoaderKind::NeoForge).unwrap();
    let listing = futures::executor::block_on(provider.versions("1.20.1")).unwrap();
    assert_eq!(listing[0].version, COORDINATE);

    for (filename, build) in [("complete.zip", COORDINATE), ("short.zip", "47.1.5")] {
        let path = temp.path().join(filename);
        curseforge_pack(&path, build);
        let pack = DesktopModpacks::inspect(&path).unwrap();
        let (kind, imported) = pack.loader().unwrap();
        assert_eq!((kind, imported), ("neoforge", build));
        let resolution = futures::executor::block_on(provider.resolve(LoaderRequest {
            game_version: pack.minecraft_version().into(),
            loader_version: Some(imported.into()),
        }))
        .unwrap();
        let LoaderResolution::Installer {
            primary: installer,
            alternate: None,
        } = resolution
        else {
            panic!("expected an installer")
        };
        assert_eq!(
            installer.url,
            format!("{MAVEN}/{COORDINATE}/forge-{COORDINATE}-installer.jar")
        );
        assert_eq!(installer.sha1.as_deref(), Some(SHA1));
    }
}

#[test]
fn inspection_exposes_only_facade_views() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("preview.mrpack");
    modrinth_pack(
        &path,
        r#"{
            "formatVersion": 1, "game": "minecraft", "name": "Preview", "versionId": "1.2.3",
            "dependencies": {"minecraft": "1.20.1"},
            "files": [{
                "path": "mods/optional.jar", "fileSize": 3,
                "downloads": ["https://cdn.modrinth.com/data/optional.jar"],
                "hashes": {
                    "sha1": "a9993e364706816aba3e25717850c26c9cd0d89d",
                    "sha512": "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
                },
                "env": {"client": "optional", "server": "unsupported"}
            }]
        }"#,
    );

    let pack = DesktopModpacks::inspect(&path).unwrap();
    assert_eq!(pack.name(), "Preview");
    assert_eq!(pack.version(), "1.2.3");
    assert_eq!(pack.source_label(), "Modrinth");
    assert_eq!(pack.minecraft_version(), "1.20.1");
    assert!(pack.loader().is_none());
    assert_eq!(pack.required_count(), 0);
    assert_eq!(pack.bundled_count(), 0);
    assert!(!pack.has_restricted_downloads());
    assert_eq!(pack.options()[0].label(), "mods/optional.jar");
}

struct ProgressHook(mpsc::Sender<ModpackProgressEvent>);

impl PostHook<ModpackProgressEvent> for ProgressHook {
    async fn after(
        &self,
        event: &EventEnvelope<ModpackProgressEvent>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0
            .send(*event.payload())
            .map_err(|_| CallbackError::Permanent)
    }
}

struct TerminalHook(mpsc::Sender<ModpackInstallTerminal>);

impl PostHook<ModpackInstallTerminal> for TerminalHook {
    async fn after(
        &self,
        event: &EventEnvelope<ModpackInstallTerminal>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0
            .send(event.payload().clone())
            .map_err(|_| CallbackError::Permanent)
    }
}

#[test]
fn cancellation_publishes_latest_progress_and_one_reserved_terminal() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let archive = root.path().join("empty.mrpack");
    modrinth_pack(
        &archive,
        r#"{
            "formatVersion": 1, "game": "minecraft", "name": "Cancelled",
            "versionId": "1", "dependencies": {"minecraft": "1.20.1"}, "files": []
        }"#,
    );
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let service = DesktopModpacks::new(data.clone(), &events);
    let pack = DesktopModpacks::inspect(&archive).unwrap();
    let handle = service
        .begin_install(
            &pack,
            ("Cancelled pack", None),
            &BTreeSet::new(),
            true,
            SettingsSnapshot::download_options(None),
            BTreeMap::new(),
        )
        .unwrap();
    let scope = handle.scope().unwrap();
    let (progresses, progress) = mpsc::channel();
    let _progress_registration = events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new("modpack-progress-test", 0, Duration::from_secs(5)),
                ProgressHook(progresses),
            ),
        )
        .unwrap();
    let (terminals, terminal) = mpsc::channel();
    let _terminal_registration = events
        .register_event(
            handle.terminal_id().unwrap(),
            Registration::post_hook(
                CallbackOptions::new("modpack-terminal-test", 0, Duration::from_secs(5)),
                TerminalHook(terminals),
            ),
        )
        .unwrap();

    handle.cancel();
    handle.run().unwrap();

    let first = progress.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(first, ModpackProgressEvent::default());
    let terminal = terminal.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(terminal.outcome(), &ModpackTerminalOutcome::Cancelled);
    assert_eq!(terminal.attempt(), scope);
    assert!(!handle.is_suspended());
    assert!(
        !data
            .path(DataPath::Profiles)
            .join("Cancelled pack")
            .exists()
    );
}

#[test]
fn unreported_game_download_ticks_do_not_replace_named_stages() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let scope = EventScope::Installation(uuid::Uuid::new_v4());
    let (progresses, progress) = mpsc::channel();
    let _progress_registration = events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new("modpack-progress-test", 0, Duration::from_secs(5)),
                ProgressHook(progresses),
            ),
        )
        .unwrap();
    let terminal = events.try_reserve(EventScope::System).unwrap();
    let mut attempt = Attempt::new(&events, scope, terminal);

    attempt.game(ModpackGameState::Preparing(ModpackGameStage::Version));
    attempt.game(ModpackGameState::Preparing(ModpackGameStage::Downloading {
        processed: 5,
        total: 1_000,
    }));
    attempt.game(ModpackGameState::Preparing(ModpackGameStage::Loader));

    let expected = [
        ModpackProgressEvent::default(),
        ModpackProgressEvent {
            pack: ModpackPackState::Planning,
            game: ModpackGameState::Preparing(ModpackGameStage::Version),
        },
        ModpackProgressEvent {
            pack: ModpackPackState::Planning,
            game: ModpackGameState::Preparing(ModpackGameStage::Loader),
        },
    ];
    for event in expected {
        assert_eq!(
            progress.recv_timeout(Duration::from_secs(5)).unwrap(),
            event
        );
    }
    attempt.finish(ModpackTerminalOutcome::Cancelled);
}

fn staged_pending(
    root: &Path,
    data: &DataDir,
    events: &DesktopEvents,
    task: &crate::desktop::downloads::TaskStages,
) -> Box<PendingInstall> {
    let archive = root.join("empty.mrpack");
    modrinth_pack(
        &archive,
        r#"{
            "formatVersion": 1, "game": "minecraft", "name": "Recovered",
            "versionId": "1", "dependencies": {"minecraft": "1.20.1"}, "files": []
        }"#,
    );
    let pack = ModpackPlugin::builtin().inspect(&archive).unwrap();
    let plan = futures::executor::block_on(pack.plan(
        &BTreeSet::new(),
        PlanOptions::default(),
        &crate::desktop::curseforge::DesktopCurseForge,
    ))
    .unwrap();
    let staged = StagedPack::new(plan, data, events, None, task.clone()).unwrap();
    fs::write(staged.staging_directory().join("marker"), b"staged").unwrap();
    Box::new(PendingInstall {
        pack: staged,
        game: Game::new("1.20.1"),
        version: Some("1.20.1".into()),
        game_attempted: false,
    })
}

fn install_inputs(folder: &str) -> InstallInputs {
    InstallInputs {
        folder: ProfileFolderName::new(folder).unwrap(),
        local: BTreeMap::new(),
        options: SettingsSnapshot::download_options(None),
    }
}

#[test]
fn a_folder_conflict_keeps_the_staged_pack_for_a_later_folder() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    use crate::desktop::downloads::{DownloadTaskKind, StageKind};
    let owner = events
        .download_center()
        .begin(
            DownloadTaskKind::Modpack,
            "Recovered",
            &[StageKind::Overrides, StageKind::Publish],
        )
        .unwrap();
    let pending = staged_pending(root.path(), &data, &events, &owner.stages());
    fs::create_dir(data.path(DataPath::Profiles).join("Blocked")).unwrap();
    let scope = EventScope::Installation(uuid::Uuid::new_v4());
    let terminal = events.try_reserve(EventScope::System).unwrap();
    let attempt = Mutex::new(Attempt::new(&events, scope, terminal));
    let context = RunContext {
        task: owner.stages(),
        minecraft: None,
        data: data.clone(),
        events,
    };

    let completed = install_pending(
        &context,
        pending,
        install_inputs("Blocked"),
        &attempt,
        &Cancellation::default(),
    );
    let Completed::NeedsFiles {
        pending,
        files,
        error,
    } = completed
    else {
        panic!("expected a resumable pending install");
    };
    assert!(files.is_empty());
    assert!(error.is_some());
    assert_eq!(
        fs::read(pending.pack.staging_directory().join("marker")).unwrap(),
        b"staged"
    );

    let completed = install_pending(
        &context,
        pending,
        install_inputs("Recovered"),
        &attempt,
        &Cancellation::default(),
    );
    assert!(matches!(completed, Completed::Installed { .. }));
    assert!(data.path(DataPath::Profiles).join("Recovered").exists());
}
