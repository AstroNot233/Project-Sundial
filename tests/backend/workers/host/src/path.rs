// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    accounts::{self, Action, Change},
    installation::{self, JavaPaths, Target},
};
use axlauncher_network::MirrorSettings;
use axlauncher_storage::{Directory, ScratchSpace};

#[test]
fn installation_and_accounts_rebuild_the_captured_roots() {
    let temp = tempfile::tempdir().unwrap();
    let mut data = DataDir::from_resolved_roots(
        RunMode::Portable,
        temp.path().join(".axolotl"),
        temp.path().join(".axolotl"),
        temp.path().join("cache"),
        temp.path().join("scratch"),
    )
    .unwrap();
    let snapshot = DataRoots::capture(&data);
    let install = installation::Command::new(
        &data,
        Target::new("26.3".into(), None),
        MirrorSettings::default(),
        1,
        JavaPaths::new(Vec::new(), Vec::new()),
    );
    let accounts = accounts::Command::new(&data, Action::Change(Change::Read));
    data.set_directory(Directory::Workspace, Some(&temp.path().join("工作区")))
        .unwrap();

    assert!(!install.uses_data(&data));
    let bytes = serde_json::to_vec(&install).unwrap();
    let install: installation::Command = serde_json::from_slice(&bytes).unwrap();
    assert!(snapshot.matches(&install.into_install().unwrap().0));
    let bytes = serde_json::to_vec(&accounts).unwrap();
    let accounts: accounts::Command = serde_json::from_slice(&bytes).unwrap();
    assert!(snapshot.matches(&accounts.into_parts().unwrap().0));
}

#[test]
fn a_disconnected_scratch_directory_does_not_invalidate_a_worker_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path()).unwrap();
    let scratch = data.path(DataPath::Temp);
    let snapshot = DataRoots::capture(&data);
    std::fs::write(scratch, b"path is no longer a directory").unwrap();

    let rebuilt = snapshot.rebuild().unwrap();
    assert_eq!(rebuilt.path(DataPath::Temp), scratch);
    assert!(rebuilt.scratch(ScratchSpace::Task).is_err());
    assert!(rebuilt.scratch(ScratchSpace::Worker).is_ok());
}

#[test]
fn a_registered_tree_is_serialized_without_exporting_the_host_lock() {
    use axlauncher_storage::{GameAccess, GameDir, GameLayout, MinecraftStaging};
    use std::sync::Arc;

    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path()).unwrap();
    let game = GameDir::new(
        temp.path(),
        GameLayout::Minecraft {
            launcher_cache: data.path(DataPath::Cache).to_path_buf(),
        },
    );
    let guard = Arc::from([game.lock(GameAccess::Install).unwrap()]);
    let stage = MinecraftStaging::new(game.root(), "name").unwrap();
    let mut command = installation::Command::new(
        &data,
        Target::new("1.20.1".into(), None),
        MirrorSettings::default(),
        1,
        JavaPaths::new(Vec::new(), Vec::new()),
    )
    .with_minecraft(
        installation::MinecraftInstall::staged(&game, "name".into(), stage.path().to_owned()),
        Arc::clone(&guard),
    );
    assert!(Arc::ptr_eq(&guard, &command.lock(&data).unwrap()));
    assert!(command.accepts("name"));
    assert!(!command.accepts("1.20.1"));
    let bytes = serde_json::to_vec(&command).unwrap();
    let mut worker: installation::Command = serde_json::from_slice(&bytes).unwrap();
    assert!(worker.lock(&data).is_err());
    let (rebuilt, _, _, _, _, native) = worker.into_install().unwrap();
    let native = native.unwrap();
    assert_eq!(native.tree(&rebuilt), game);
    assert_eq!(native.staging(), Some(stage.path()));
}

#[test]
fn the_worker_lock_preserves_workspace_access_after_the_caller_drops_it() {
    use axlauncher_storage::{WorkspaceAccess, lock_workspace};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let data = DataDir::from_resolved_roots(
        RunMode::Installed,
        root.to_owned(),
        root.join(".axolotl"),
        root.join("cache"),
        root.join("scratch"),
    )
    .unwrap();
    let mut command = installation::Command::new(
        &data,
        Target::new("1.21.11".into(), None),
        MirrorSettings::default(),
        1,
        JavaPaths::new(Vec::new(), Vec::new()),
    );
    assert!(command.lock(&data).is_err());
    let workspace = lock_workspace(&data, WorkspaceAccess::Shared).unwrap();
    let reaper = command
        .with_workspace_lock(Some(&workspace))
        .unwrap()
        .lock(&data)
        .unwrap();
    drop(workspace);
    assert!(lock_workspace(&data, WorkspaceAccess::Relocate).is_err());
    drop(reaper);
    assert!(lock_workspace(&data, WorkspaceAccess::Relocate).is_ok());
}

#[test]
fn a_java_only_install_can_run_while_shared_game_files_are_locked_for_launch() {
    use axlauncher_storage::GameAccess;

    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let game_lock = data.game().lock(GameAccess::Launch).unwrap();
    let mut command = installation::Command::new(
        &data,
        Target::new("fabric-loader-1.21.11".into(), None),
        MirrorSettings::default(),
        1,
        JavaPaths::new(Vec::new(), Vec::new()),
    )
    .with_required_java(21);
    let bytes = serde_json::to_vec(&command).unwrap();
    let worker: installation::Command = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(worker.required_java(), Some(21));
    assert!(worker.accepts("fabric-loader-1.21.11"));
    assert!(command.lock(&data).unwrap().is_empty());
    drop(game_lock);
}
