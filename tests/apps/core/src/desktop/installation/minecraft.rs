// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;

use axlauncher_storage::VersionPath;

use super::*;
use crate::desktop::events::DesktopLifecycle;
use crate::desktop::instance_model::{InstanceRoot, discover_root};
use crate::desktop::settings::DesktopSettings;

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
        let stage = pack.target.stage.staging().to_owned();
        let tree = pack.target.tree.clone();
        let result = pack.publish(&data, &lifecycle.events(), &vanilla());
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
        pack.publish(&data, &lifecycle.events(), &vanilla())
            .is_err()
    );
    drop(held);
    assert!(!tree.versions().join("Locked pack").exists());
}

fn register_root(data: &DataDir, parent: &Path) -> MinecraftRoot {
    let directory = parent.join("minecraft");
    fs::create_dir(&directory).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let settings = DesktopSettings::new(data.clone(), &lifecycle.events())
        .roots()
        .register_minecraft_root(&directory)
        .unwrap();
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
