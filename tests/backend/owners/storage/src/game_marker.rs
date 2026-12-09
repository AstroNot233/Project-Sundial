// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{WorkspaceAccess, lock_workspace, marked_child::MarkedChild};

#[test]
fn marked_games_block_relocation_until_the_process_exits() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let marker = GameMarker::new(&data, uuid::Uuid::new_v4()).jvm_argument();
    assert!(!marker.contains(&root.path().to_string_lossy().to_string()));
    let child = MarkedChild::spawn(&marker);
    assert!(workspace_games_running(&data).unwrap());
    assert_eq!(
        lock_workspace(&data, WorkspaceAccess::Relocate)
            .unwrap_err()
            .kind(),
        io::ErrorKind::ResourceBusy
    );
    drop(child);
    assert!(!workspace_games_running(&data).unwrap());
    assert!(lock_workspace(&data, WorkspaceAccess::Relocate).is_ok());
}

#[test]
fn another_data_roots_marker_is_ignored() {
    let root = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let other = DataDir::isolated(other.path()).unwrap();
    let attempt = uuid::Uuid::new_v4();
    let marker = GameMarker::new(&other, attempt).jvm_argument();
    let _child = MarkedChild::spawn(&marker);
    assert!(!workspace_games_running(&data).unwrap());
    assert_eq!(marker, GameMarker::new(&other, attempt).jvm_argument());
}
