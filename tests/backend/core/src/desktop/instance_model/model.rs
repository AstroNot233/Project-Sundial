// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::GameLayout;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use axlauncher_storage::{DirectoryDocument, VersionPath};

use super::*;
use crate::desktop::instance_discovery::{
    discover_changed_root, discover_root, minecraft_tree, read_snapshot,
};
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
    let root = data.clone().into();
    assert_ne!(first.scope(&root, &events), second.scope(&root, &events));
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
    assert!(discover_changed_root(&data, &root, before.directory_snapshot()).is_none());
    let native = minecraft_root(&data, temp.path().join("minecraft"), r#"{"id":"same"}"#);
    let native_before = discover_root(&data, &native);
    profile::create(
        data.path(DataPath::Profiles),
        "External",
        profile::Game::new("1.20.1"),
    )
    .unwrap();
    let after = discover_changed_root(&data, &root, before.directory_snapshot()).unwrap();
    assert_eq!(after.instances.len(), 1);
    assert!(
        !before
            .directory_snapshot()
            .same_scan(after.directory_snapshot())
    );
    assert!(discover_changed_root(&data, &root, after.directory_snapshot()).is_none());
    assert!(
        discover_changed_root(&data, &native, native_before.directory_snapshot()).is_none(),
        "initial: {:?}, current: {:?}",
        native_before.directory_snapshot(),
        read_snapshot(&data, &native),
    );
}

#[test]
fn a_change_inside_an_existing_instance_directory_triggers_discovery() {
    use std::fs::{File, FileTimes};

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
    let after = discover_changed_root(&data, &root, before.directory_snapshot()).unwrap();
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

#[test]
fn in_place_version_edits_refresh_canonical_and_renamed_documents() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("data")).unwrap();
    let original = r#"{"id":"same","clientVersion":"1.20.1"}"#;
    for folder in ["canonical", "renamed"] {
        let root = minecraft_root(&data, temp.path().join(folder), original);
        let InstanceRoot::Minecraft(registration) = &root else {
            unreachable!()
        };
        let tree = minecraft_tree(&data, registration);
        let mut document = tree.version_path("same", VersionPath::Document);
        if folder == "renamed" {
            let renamed = document.with_file_name("alternate.json");
            fs::rename(&document, &renamed).unwrap();
            document = renamed;
        }
        let before = discover_root(&data, &root);
        assert!(discover_changed_root(&data, &root, before.directory_snapshot()).is_none());
        rewrite_in_place(&document, &original.replace("1.20.1", "1.21.1"));
        let after = discover_changed_root(&data, &root, before.directory_snapshot()).unwrap();
        assert_eq!(after.instances[0].game().unwrap().base(), Some("1.21.1"));
    }
}

#[test]
fn in_place_settings_edits_refresh_the_native_working_directory() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("data")).unwrap();
    let root = minecraft_root(&data, temp.path().join("minecraft"), r#"{"id":"same"}"#);
    let first = discover_root(&data, &root);
    let directory = first.instances[0].location().directory();
    let sidecar = ManagedFile::MinecraftInstanceSettings.path(directory);
    fs::create_dir_all(sidecar.parent().unwrap()).unwrap();
    fs::write(&sidecar, r#"{"schema_version":1,"isolated":true }"#).unwrap();
    let before = discover_root(&data, &root);
    let previous = directory.metadata().unwrap().modified().unwrap();
    rewrite_in_place(&sidecar, r#"{"schema_version":1,"isolated":false}"#);
    assert_eq!(directory.metadata().unwrap().modified().unwrap(), previous);
    let after = discover_changed_root(&data, &root, before.directory_snapshot()).unwrap();
    assert_eq!(
        after.instances[0].location().working_directory(),
        root.path(&data)
    );
}

#[test]
fn in_place_workspace_profile_edits_refresh_the_display_name() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path().join("data")).unwrap();
    let root = InstanceRoot::Workspace;
    let directory = profile::create(
        data.path(DataPath::Profiles),
        "Before",
        profile::Game::new("1.20.1"),
    )
    .unwrap();
    let document = DirectoryDocument::Profile.path(&directory);
    let before = discover_root(&data, &root);
    let edited = fs::read_to_string(&document)
        .unwrap()
        .replace("Before", "Edited");
    rewrite_in_place(&document, &edited);
    let after = discover_changed_root(&data, &root, before.directory_snapshot()).unwrap();
    assert_eq!(after.instances[0].name(), "Edited");
}

fn rewrite_in_place(path: &Path, contents: &str) {
    let parent = path.parent().unwrap();
    let unchanged = parent.metadata().unwrap().modified().unwrap();
    let previous = path.metadata().unwrap().modified().unwrap();
    fs::write(path, contents).unwrap();
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(previous - Duration::from_secs(5))
        .unwrap();
    assert_eq!(parent.metadata().unwrap().modified().unwrap(), unchanged);
}

#[test]
fn an_invalidated_root_is_read_again_even_when_its_directories_are_unchanged() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    profile::create(
        data.path(DataPath::Profiles),
        "Fixture",
        profile::Game::new("1.21.11"),
    )
    .unwrap();
    let mut discovery = discover_root(&data, &InstanceRoot::Workspace);
    let unchanged = discovery.directory_snapshot().clone();
    assert!(discover_changed_root(&data, &InstanceRoot::Workspace, &unchanged).is_none());
    discovery.invalidate();
    let reread = discover_changed_root(
        &data,
        &InstanceRoot::Workspace,
        discovery.directory_snapshot(),
    );
    assert_eq!(reread.unwrap().instances.len(), 1);
}
