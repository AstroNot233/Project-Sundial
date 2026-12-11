// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::accounts::{self, Action, Change};
use axlauncher_storage::{Directory, ScratchSpace};

#[test]
fn accounts_rebuild_the_captured_roots() {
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
    let accounts = accounts::Command::new(&data, Action::Change(Change::Read));
    data.set_directory(Directory::Workspace, Some(&temp.path().join("工作区")))
        .unwrap();

    let bytes = serde_json::to_vec(&accounts).unwrap();
    let accounts: accounts::Command = serde_json::from_slice(&bytes).unwrap();
    let rebuilt = accounts.into_parts().unwrap().0;
    let expected = snapshot.rebuild().unwrap();
    assert_eq!(rebuilt.identity(), expected.identity());
    for path in [DataPath::Cache, DataPath::Workspace, DataPath::Temp] {
        assert_eq!(rebuilt.path(path), expected.path(path));
    }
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
