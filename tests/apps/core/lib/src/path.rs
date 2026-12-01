// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    accounts::{self, Action, Change},
    installation::{self, JavaPaths, Target},
};

#[test]
fn installation_and_accounts_rebuild_the_captured_roots() {
    let temp = tempfile::tempdir().unwrap();
    let mut data = DataDir::isolated(temp.path()).unwrap();
    for (kind, name) in [
        (Directory::AppCache, "cache"),
        (Directory::Workspace, "工作区"),
        (Directory::AppTemp, "scratch"),
    ] {
        data.set_directory(kind, Some(&temp.path().join(name)))
            .unwrap();
    }
    let snapshot = DataRoots::capture(&data);
    let install = installation::Command::new(
        &data,
        Target::new("26.3".into(), None),
        Default::default(),
        1,
        JavaPaths::new(Vec::new(), Vec::new()),
    );
    let accounts = accounts::Command::new(&data, Action::Change(Change::Read));
    data.set_directory(Directory::Workspace, None).unwrap();

    assert!(!install.uses_data(&data));
    let bytes = serde_json::to_vec(&install).unwrap();
    let install: installation::Command = serde_json::from_slice(&bytes).unwrap();
    assert!(snapshot.matches(&install.into_install().unwrap().0));
    let bytes = serde_json::to_vec(&accounts).unwrap();
    let accounts: accounts::Command = serde_json::from_slice(&bytes).unwrap();
    assert!(snapshot.matches(&accounts.into_parts().unwrap().0));
}
