// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;
use std::path::PathBuf;

use axlauncher_core::desktop::{
    events::{DesktopEvents, DesktopLifecycle},
    installation::{InstallRequest, InstallTarget},
    instance_model::{Instance, InstanceRoot, discover_root},
    instance_settings::{EditCancellation, InstanceTarget},
    launching::{LaunchFailure, LaunchJob, Player},
    settings::{
        DownloadOptions, SettingsRequest, SettingsSnapshot, bootstrap::load_startup_with_events,
    },
};
use axlauncher_install::prepare::Progress;
use axlauncher_launch::{Session, version};
use axlauncher_state::{DownloadSource, SourcePreference, profile::Game};
use axlauncher_storage::{DataDir, DataPath, VersionPath};

use super::Fixture;

const BASE: &str = "1.20.1";
const BUILD: &str = "47.4.28";
const NAME: &str = "Axolotl Forge smoke";

#[test]
fn native_minecraft_forge_install_and_repair() {
    if std::env::var("AXLAUNCHER_NATIVE_FORGE_SMOKE").as_deref() != Ok("1") {
        return;
    }
    let fixture = Fixture::new();
    fixture
        .images
        .configure_for_executable(fixture.source_executable.clone());
    let data = DataDir::isolated(fixture.root.path().join("launcher")).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let catalog = register_minecraft(&data, fixture.root.path(), &events);
    let root = catalog.minecraft_roots().next().unwrap();
    if let Some(java) = std::env::var_os("AXLAUNCHER_FORGE_SMOKE_JAVA") {
        axlauncher_core::desktop::java::add(&data, &PathBuf::from(java)).unwrap();
    }
    let game = Game::new(BASE).with_loader("forge", Some(BUILD.into()));
    let options = DownloadOptions::from_snapshot(Some(&catalog));
    let install = InstallRequest::new(
        &data,
        InstallTarget::for_game(&game).unwrap(),
        options.clone(),
        &events,
    )
    .unwrap();
    install
        .install_minecraft(root, NAME, |progress| report("install", progress))
        .unwrap();

    let registered = InstanceRoot::Minecraft(root.clone());
    let entry = find(&data, &registered, NAME);
    let output = verify_installation(&entry);
    fs::remove_file(&output).unwrap();
    let session = Session::offline("SmokeTest");
    let launch =
        LaunchJob::for_instance(&data, &entry, "SmokeTest".into(), Some(&catalog)).unwrap();
    let result = launch
        .begin(&events)
        .unwrap()
        .run(Player::Offline(session.clone()), options.clone());
    let Err(LaunchFailure::NeedsInstall(reason)) = result else {
        panic!("expected a missing processor output: {result:?}")
    };
    assert!(reason.contains(&output.display().to_string()), "{reason}");
    let repair = InstallRequest::new(
        &data,
        InstallTarget::for_instance(&entry).unwrap(),
        options,
        &events,
    )
    .unwrap();
    repair
        .repair_minecraft(&entry, |progress| report("repair", progress))
        .unwrap();
    assert!(output.is_file());

    verify_renamed(&data, &registered, &entry, &events, &catalog, &session);
}

fn register_minecraft(
    data: &DataDir,
    parent: &std::path::Path,
    events: &DesktopEvents,
) -> SettingsSnapshot {
    let directory = parent.join("minecraft");
    fs::create_dir(&directory).unwrap();
    let (_, client) = load_startup_with_events(data.clone(), events);
    super::run(
        client
            .unwrap()
            .submit(SettingsRequest::AddMinecraftRoot(directory)),
    )
    .unwrap();
    let client = load_startup_with_events(data.clone(), events).1.unwrap();
    super::run(client.submit(SettingsRequest::DownloadSource(
        DownloadSource::MinecraftFiles,
        SourcePreference::OfficialOnly,
    )))
    .unwrap();
    axlauncher_core::desktop::settings::SettingsClient::load(data).unwrap()
}

fn report(phase: &str, progress: Progress) {
    if let Progress::Downloading { processed, total } = progress
        && processed % 500 != 0
        && processed != total
    {
        return;
    }
    eprintln!("{phase} {progress:?}");
}

fn verify_renamed(
    data: &DataDir,
    registered: &InstanceRoot,
    entry: &Instance,
    events: &axlauncher_core::desktop::events::DesktopEvents,
    catalog: &SettingsSnapshot,
    session: &Session,
) {
    let new_name = "雪 Forge smoke";
    let renamed = InstanceTarget::from_instance(entry, data)
        .unwrap()
        .rename_minecraft(data, events, new_name, &EditCancellation::default())
        .unwrap();
    let renamed_entry = find(data, registered, new_name);
    assert_eq!(renamed_entry.location().directory(), renamed);
    assert!(
        renamed_entry
            .location()
            .tree()
            .natives(new_name)
            .unwrap()
            .starts_with(data.path(DataPath::Cache))
    );
    let command = LaunchJob::for_instance(data, &renamed_entry, "SmokeTest".into(), Some(catalog))
        .unwrap()
        .preview(session)
        .unwrap();
    assert_eq!(command.working_directory, renamed);
}

fn find(data: &DataDir, root: &InstanceRoot, name: &str) -> Instance {
    discover_root(data, root)
        .instances
        .into_iter()
        .find(|entry| entry.name() == name)
        .unwrap()
}

fn verify_installation(entry: &Instance) -> PathBuf {
    let location = entry.location();
    let tree = location.tree();
    let bytes = fs::read(tree.version_path(NAME, VersionPath::Document)).unwrap();
    let manifest: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(manifest["id"], NAME);
    assert_eq!(manifest["clientVersion"], BASE);
    assert!(manifest.get("inheritsFrom").is_none());
    assert!(manifest.get("processors").is_none());
    assert!(!tree.versions().join(BASE).exists());
    let coordinate = format!("net.minecraftforge:forge:{BASE}-{BUILD}:client");
    let output = tree
        .libraries()
        .join(version::maven_path(&coordinate).unwrap());
    assert!(output.is_file());
    output
}
