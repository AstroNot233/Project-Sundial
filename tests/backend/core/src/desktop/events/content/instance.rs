// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{fs, path::Path};

use axlauncher_minecraft_instances::{FolderEdits, SettingChange};
use axlauncher_state::profile::{ContentFileStamp, ContentRemoval, ContentReplacement};
use axlauncher_storage::{GameAccess, GameDir, GameLayout, VersionPath};

use super::*;
use crate::desktop::instance_discovery::discover_root;
use crate::desktop::instance_model::InstanceRoot;
use crate::desktop::{bootstrap::load_startup_with_events, settings::SettingsRequest};

struct Minecraft {
    _temp: tempfile::TempDir,
    data: DataDir,
    tree: GameDir,
    root: InstanceRoot,
}

impl Minecraft {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let data = DataDir::isolated(temp.path().join("launcher")).unwrap();
        let directory = temp.path().join("minecraft");
        fs::create_dir(&directory).unwrap();
        let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
        let (_, client) = load_startup_with_events(data.clone(), &lifecycle.events());
        let committed = futures::executor::block_on(
            client
                .unwrap()
                .submit(SettingsRequest::AddMinecraftRoot(directory)),
        )
        .unwrap()
        .unwrap();
        let settings = committed.payload().snapshot();
        let root = settings.minecraft_roots().next().unwrap().clone();
        let tree = GameDir::new(
            root.path(),
            GameLayout::Minecraft {
                launcher_cache: data.path(DataPath::Cache).to_owned(),
            },
        );
        Self {
            _temp: temp,
            data,
            tree,
            root: InstanceRoot::Minecraft(root),
        }
    }

    fn instance(&self, name: &str, isolated: bool) -> ContentInstance {
        fs::create_dir_all(self.tree.versions().join(name)).unwrap();
        fs::write(
            self.tree.version_path(name, VersionPath::Document),
            format!("{{\"id\":\"{name}\"}}"),
        )
        .unwrap();
        FolderEdits::new(&self.tree, name)
            .unwrap()
            .configure(SettingChange::Isolation(isolated))
            .unwrap();
        discover_root(&self.data, &self.root)
            .instances
            .into_iter()
            .find(|entry| entry.name() == name)
            .and_then(|entry| entry.content_instance())
            .unwrap()
    }
}

#[test]
fn native_content_edits_use_the_isolated_or_shared_game_directory() {
    let minecraft = Minecraft::new();
    for (name, isolated) in [("isolated", true), ("shared", false)] {
        let instance = minecraft.instance(name, isolated);
        let expected = if isolated {
            instance.directory()
        } else {
            minecraft.tree.root()
        };
        assert_eq!(instance.game_directory(), expected);
        assert_eq!(
            instance.cache_path(),
            ManagedFile::MinecraftContentCache.path(expected)
        );
        let mods = ManagedFile::InstanceMods.path(expected);
        fs::create_dir(&mods).unwrap();
        let original = mods.join("old.jar");
        fs::write(&original, b"old").unwrap();
        let writer = instance.files(&minecraft.data).unwrap();
        writer
            .set_enabled("mods/old.jar", stamp(&original), false)
            .unwrap();
        let disabled = mods.join("old.jar.disabled");
        let stage = writer.stage().unwrap();
        assert!(
            stage
                .path()
                .starts_with(ManagedFile::MinecraftContentStaging.path(expected))
        );
        let staged = stage.path().join("new.jar");
        fs::write(&staged, b"new").unwrap();
        let result = writer
            .replace(ContentReplacement {
                old_relative_path: "mods/old.jar.disabled",
                expected: stamp(&disabled),
                staged: &staged,
                new_file_name: "new.jar",
            })
            .unwrap();
        assert_eq!(result.relative_path, "mods/new.jar.disabled");
        let replacement = mods.join("new.jar.disabled");
        assert_eq!(fs::read(&replacement).unwrap(), b"new");
        writer
            .remove(
                &result.relative_path,
                stamp(&replacement),
                ContentRemoval::Permanent,
            )
            .unwrap();
        assert!(!replacement.exists());
    }
}

#[test]
fn shared_instances_use_one_cache_and_respect_each_others_running_game() {
    let minecraft = Minecraft::new();
    let first = minecraft.instance("first", false);
    let second = minecraft.instance("second", false);
    assert_eq!(first.cache_path(), second.cache_path());
    let game = minecraft
        .tree
        .lock(GameAccess::PlayContent(first.game_directory()))
        .unwrap();
    assert!(matches!(
        second.files(&minecraft.data),
        Err(ContentFileError::InUse)
    ));
    second.write_cache(|_| Ok(())).unwrap();
    drop(game);
    assert!(second.files(&minecraft.data).is_ok());
    FolderEdits::new(&minecraft.tree, "second")
        .unwrap()
        .configure(SettingChange::Isolation(true))
        .unwrap();
    assert!(matches!(
        second.files(&minecraft.data),
        Err(ContentFileError::InstanceChanged)
    ));
}

#[test]
fn native_content_inventory_finds_packs_in_the_physical_game_directory() {
    let minecraft = Minecraft::new();
    for (name, isolated) in [("isolated", true), ("shared", false)] {
        let instance = minecraft.instance(name, isolated);
        let relative = "saves/Example/datapacks/pack.zip";
        let archive = instance.game_directory().join(relative);
        fs::create_dir_all(archive.parent().unwrap()).unwrap();
        fs::write(&archive, b"pack").unwrap();

        super::super::round::sync_inventory(&instance).unwrap();
        let entries =
            super::super::listing::cached_entries(&instance, &instance.read_cache().unwrap())
                .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].relative_path, relative);
        assert_eq!(entries[0].kind(), profile::ResourceKind::DataPack);
        assert_eq!(
            instance.location(&minecraft.data, Some(relative)).unwrap(),
            archive
        );
    }
}

fn stamp(path: &Path) -> ContentFileStamp {
    let file = fs::metadata(path).unwrap();
    ContentFileStamp {
        size: file.len(),
        modified: file.modified().unwrap(),
    }
}
