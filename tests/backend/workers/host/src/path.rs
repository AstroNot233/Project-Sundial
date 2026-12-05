// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    accounts::{self, Action, Change},
    installation::{self, JavaPaths, Target},
};
use axlauncher_network::MirrorSettings;
use axlauncher_storage::{DataPath, ScratchSpace};

#[test]
fn installation_and_accounts_rebuild_the_captured_roots() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("工作区");
    let data = DataDir::from_resolved_roots(
        Layers::new(
            temp.path().to_owned(),
            temp.path().join("device-user"),
            archive.clone(),
            Some(archive.join("account 雪")),
        ),
        RunMode::Portable,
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
    assert!(!install.uses_data(&DataDir::isolated(temp.path()).unwrap()));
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
    let scratch = data.path(DataPath::Temp).to_owned();
    let snapshot = DataRoots::capture(&data);
    std::fs::write(&scratch, b"path is no longer a directory").unwrap();

    let rebuilt = snapshot.rebuild().unwrap();
    assert_eq!(rebuilt.path(DataPath::Temp), scratch);
    assert!(rebuilt.scratch(ScratchSpace::Task).is_err());
    assert!(rebuilt.scratch(ScratchSpace::Worker).is_ok());
}

#[test]
fn a_worker_rejects_older_roots_versions_and_relative_paths() {
    let temp = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(temp.path()).unwrap();
    let mut roots = DataRoots::capture(&data);
    roots.version = 1;
    assert_eq!(
        roots.rebuild().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    let mut roots = DataRoots::capture(&data);
    roots.archive = "relative".into();
    assert_eq!(
        roots.rebuild().unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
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
    let command = installation::Command::new(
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
    let worker: installation::Command = serde_json::from_slice(&bytes).unwrap();
    assert!(worker.lock(&data).is_err());
    let (rebuilt, _, _, _, _, native) = worker.into_install().unwrap();
    let native = native.unwrap();
    assert_eq!(native.tree(&rebuilt), game);
    assert_eq!(native.staging(), Some(stage.path()));
}
