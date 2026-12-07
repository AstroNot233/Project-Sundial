// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;

use axlauncher_storage::VersionPath;

use super::*;
use crate::desktop::events::DesktopLifecycle;
use crate::desktop::instance_model::{InstanceRoot, discover_root};
use crate::desktop::modpacks::ModpackProgressEvent;
use crate::desktop::settings::SettingsSnapshot;
use crate::desktop::{bootstrap::load_startup_with_events, settings::SettingsRequest};
use axlauncher_event::{EventEnvelope, EventOrigin, EventScope};

fn cause() -> axlauncher_event::EventMetadata {
    *EventEnvelope::new(
        EventScope::System,
        EventOrigin::User,
        ModpackProgressEvent::default(),
    )
    .metadata()
}

#[test]
fn native_pack_publishes_overrides_and_game_files_together_or_drops_the_stage() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let root = register_root(&data, temp.path());
    let registered = InstanceRoot::Minecraft(root.clone());
    let lifecycle = DesktopLifecycle::start().unwrap();
    for (name, valid) in [("Complete pack", true), ("Failed pack", false)] {
        let pack = staged_pack(&data, &root, name, valid);
        assert!(
            pack.check_pack_path(&format!("{name}.jar/foreign"))
                .is_err()
        );
        assert!(pack.check_pack_path(&format!("{name}.JSON")).is_err());
        for path in [
            "AXLauncher/instance.json",
            "AXLAUNCHER/instance.json",
            "AXLauncher",
        ] {
            assert!(pack.check_pack_path(path).is_err());
        }
        assert!(pack.check_pack_path("config/game.toml").is_ok());
        let stage = pack.target.stage.staging().to_owned();
        let tree = pack.target.tree.clone();
        let result = pack.publish(&data, &lifecycle.events(), &vanilla(), &cause());
        if valid {
            assert_published(&data, &registered, &tree, name, result.unwrap());
        } else {
            assert!(result.is_err());
            assert!(!tree.versions().join(name).exists());
        }
        assert!(!stage.exists());
    }
}

#[test]
fn native_pack_publication_takes_the_root_install_lock_again() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let root = register_root(&data, temp.path());
    let lifecycle = DesktopLifecycle::start().unwrap();
    let pack = staged_pack(&data, &root, "Locked pack", true);
    let tree = pack.target.tree.clone();
    let held = tree.lock(GameAccess::Install).unwrap();
    assert!(
        pack.publish(&data, &lifecycle.events(), &vanilla(), &cause())
            .is_err()
    );
    drop(held);
    assert!(!tree.versions().join("Locked pack").exists());
}

#[test]
fn native_install_rejection_delivers_the_reserved_terminal() {
    use crate::desktop::events::UiDelivery;
    use std::{sync::mpsc, time::Duration};

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let root = register_root(&data, temp.path());
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let request = InstallRequest::new(
        &data,
        vanilla(),
        SettingsSnapshot::download_options(None),
        &events,
    )
    .unwrap();
    let (send, receive) = mpsc::channel();
    let _subscription = events
        .subscribe_terminal::<InstallTerminal>(
            request.terminal_id(),
            "rejected-install",
            move |event| match send.send(event.payload().outcome()) {
                Ok(()) => UiDelivery::Delivered,
                Err(_) => UiDelivery::Closed,
            },
        )
        .unwrap();

    assert!(request.install_minecraft(&root, "", drop).is_err());
    assert_eq!(
        receive.recv_timeout(Duration::from_secs(5)).unwrap(),
        InstallOutcome::Failed,
    );
}

#[test]
fn native_repair_reserves_the_version_and_shared_working_directory() {
    use axlauncher_minecraft_instances::{FolderEdits, SettingChange};

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
    let root = register_root(&data, temp.path());
    let name = "Shared game";
    let pack = staged_pack(&data, &root, name, true);
    let tree = pack.target.tree.clone();
    pack.target.stage.publish("1.20.1").unwrap();
    FolderEdits::new(&tree, name)
        .unwrap()
        .configure(SettingChange::Isolation(false))
        .unwrap();
    let instance = discover_root(&data, &InstanceRoot::Minecraft(root))
        .instances
        .remove(0);
    assert_eq!(instance.location().working_directory(), tree.root());
    let lifecycle = DesktopLifecycle::start().unwrap();
    let request = InstallRequest::new(
        &data,
        InstallTarget::for_instance(&instance).unwrap(),
        SettingsSnapshot::download_options(None),
        &lifecycle.events(),
    )
    .unwrap();

    let active = [
        GameAccess::PlayVersion(name),
        GameAccess::PlayContent(tree.root()),
    ];
    for access in active {
        let playing = tree.lock(access).unwrap();
        assert!(repair_command(&request, &instance).is_err());
        assert!(tree.lock(GameAccess::Install).is_ok());
        drop(playing);
    }
    let (job, locks) = repair_command(&request, &instance).unwrap();
    assert_eq!(job.repair_directory(), Some(tree.root()));
    let worker_locks = Arc::clone(&locks);
    drop(locks);
    for access in active {
        assert!(tree.lock(access).is_err());
    }
    drop(worker_locks);
    for access in active {
        assert!(tree.lock(access).is_ok());
    }
}

fn register_root(data: &DataDir, parent: &Path) -> MinecraftRoot {
    let directory = parent.join("minecraft");
    fs::create_dir(&directory).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let (_, client) = load_startup_with_events(data.clone(), &lifecycle.events());
    let committed = futures::executor::block_on(
        client
            .unwrap()
            .submit(SettingsRequest::AddMinecraftRoot(directory)),
    )
    .unwrap()
    .unwrap();
    let settings = committed.payload().snapshot();
    settings.minecraft_roots().next().unwrap().clone()
}

/// A stage with a bundled mod and, when `prepared`, the files the installer stages.
fn staged_pack(
    data: &DataDir,
    root: &MinecraftRoot,
    name: &str,
    prepared: bool,
) -> StagedMinecraftPack {
    let pack = StagedMinecraftPack::new(
        data,
        root,
        name,
        MinecraftPackSource {
            provider: "Modrinth".into(),
            project_id: None,
            version_id: "1".into(),
            file_name: None,
        },
    )
    .unwrap();
    let mods = ManagedFile::InstanceMods.path(pack.directory());
    fs::create_dir(&mods).unwrap();
    fs::write(mods.join("bundled.jar"), b"bundled").unwrap();
    if prepared {
        let stage = pack.target.stage.staging();
        fs::write(
            ManagedFile::MinecraftStagedClient(name).path(stage),
            b"client",
        )
        .unwrap();
        fs::write(
            ManagedFile::MinecraftVanillaInput.path(stage),
            br#"{"id":"1.20.1"}"#,
        )
        .unwrap();
    }
    pack
}

fn vanilla() -> InstallTarget {
    InstallTarget::for_game(&Game::new("1.20.1")).unwrap()
}

fn assert_published(
    data: &DataDir,
    root: &InstanceRoot,
    tree: &GameDir,
    name: &str,
    published: PathBuf,
) {
    assert_eq!(published, tree.versions().join(name));
    assert_eq!(
        fs::read(
            ManagedFile::InstanceMods
                .path(&published)
                .join("bundled.jar")
        )
        .unwrap(),
        b"bundled"
    );
    assert!(tree.version_path(name, VersionPath::Document).is_file());
    let instance = discover_root(data, root).instances.remove(0);
    assert_eq!(instance.location().working_directory(), published);
    assert!(instance.content_instance().unwrap().is_modpack());
}
