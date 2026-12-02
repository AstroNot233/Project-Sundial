// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::fs;
use std::path::PathBuf;

use axlauncher_storage::VersionPath;

use super::*;
use crate::desktop::{events::DesktopLifecycle, launching::LaunchJob};

fn minecraft_root(data: &DataDir, root: PathBuf, document: &str) -> InstanceRoot {
    let game = GameDir::new(
        &root,
        GameLayout::Minecraft {
            launcher_cache: (data.path(DataPath::Cache)).to_path_buf(),
        },
    );
    let path = game.version_path("same", VersionPath::Document);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, document).unwrap();
    InstanceRoot::Minecraft(MinecraftRoot::new(root))
}

#[test]
fn the_desktop_projects_both_layouts_and_keeps_two_roots_distinct() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("data")).unwrap();
    profile::create(
        data.path(DataPath::Profiles),
        "same",
        profile::Game::new("1.20.1"),
    )
    .unwrap();
    let workspace = discover_root(&data, &InstanceRoot::Workspace);
    let profile = &workspace.instances[0];
    assert_eq!(profile.location().tree().root(), data.game().root());
    assert_eq!(
        profile.location().working_directory(),
        profile.location().directory()
    );

    let first = minecraft_root(
        &data,
        temp.path().join("one"),
        r#"{"id":"same","clientVersion":"1.20.1"}"#,
    );
    let second = minecraft_root(
        &data,
        temp.path().join("two"),
        r#"{"id":"same","clientVersion":"1.21.1"}"#,
    );
    let first_rows = discover_root(&data, &first);
    let second_rows = discover_root(&data, &second);
    let first_instance = &first_rows.instances[0];
    let second_instance = &second_rows.instances[0];
    assert_eq!(first_instance.name(), second_instance.name());
    assert_ne!(first_instance.id(), second_instance.id());
    assert_ne!(profile.id(), first_instance.id());
    assert_eq!(first_instance.game().unwrap().base(), Some("1.20.1"));
    assert_eq!(second_instance.game().unwrap().base(), Some("1.21.1"));

    let desktop = DesktopLifecycle::start().unwrap();
    let events = desktop.events();
    assert_ne!(first.scope(&data, &events), second.scope(&data, &events));
    let job = LaunchJob::for_instance(&data, second_instance, "Player".into(), None).unwrap();
    assert_eq!(job.game_root(), second.path(&data));
    assert_eq!(
        job.instance_directory(),
        second_instance.location().working_directory()
    );
    assert_eq!(job.version_id(), "same");
}
