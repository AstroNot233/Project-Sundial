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

#[test]
fn directory_checks_rescan_only_the_changed_roots() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("data")).unwrap();
    let root = InstanceRoot::Workspace;
    let before = discover_root(&data, &root);
    assert!(
        before
            .directory_snapshot()
            .discover_if_changed(&data, &root)
            .is_none()
    );
    let native = minecraft_root(&data, temp.path().join("minecraft"), r#"{"id":"same"}"#);
    let native_before = discover_root(&data, &native);
    profile::create(
        data.path(DataPath::Profiles),
        "External",
        profile::Game::new("1.20.1"),
    )
    .unwrap();
    let after = before
        .directory_snapshot()
        .discover_if_changed(&data, &root)
        .unwrap();
    assert_eq!(after.instances.len(), 1);
    assert!(
        !before
            .directory_snapshot()
            .same_scan(after.directory_snapshot())
    );
    assert!(
        after
            .directory_snapshot()
            .discover_if_changed(&data, &root)
            .is_none()
    );
    assert!(
        native_before
            .directory_snapshot()
            .discover_if_changed(&data, &native)
            .is_none(),
        "initial: {:?}, current: {:?}",
        native_before.directory_snapshot(),
        InstanceDirectorySnapshot::read(&data, &native),
    );
}

#[test]
fn a_change_inside_an_existing_instance_directory_triggers_discovery() {
    use std::fs::{File, FileTimes};
    use std::time::Duration;

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("data")).unwrap();
    let root = minecraft_root(&data, temp.path().join("minecraft"), r#"{"id":"same"}"#);
    let before = discover_root(&data, &root);
    let entry = before.instances.first().unwrap().location();
    let tree = entry.tree();
    let document = tree.version_path("same", VersionPath::Document);
    let previous = entry.directory().metadata().unwrap().modified().unwrap();
    fs::write(document, r#"{"id":"same","clientVersion":"1.20.1"}"#).unwrap();
    set_directory_time(entry.directory(), previous - Duration::from_secs(5));
    let after = before
        .directory_snapshot()
        .discover_if_changed(&data, &root)
        .unwrap();
    assert_eq!(after.instances[0].game().unwrap().base(), Some("1.20.1"));

    fn set_directory_time(path: &Path, modified: SystemTime) {
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x02000000;
            options
                .access_mode(FILE_WRITE_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        }
        options
            .open(path)
            .unwrap()
            .set_times(FileTimes::new().set_modified(modified))
            .unwrap();
    }
}
