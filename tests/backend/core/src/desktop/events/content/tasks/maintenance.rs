// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use super::*;

#[test]
fn game_launch_and_foreground_reads_preempt_background_work() {
    let tasks = ContentTasks::new();
    let background = tasks.begin_maintenance().unwrap();
    let running = tasks.hold_running(Path::new("game")).unwrap();
    assert!(background.is_cancelled());
    lock_state(&tasks.state).maintenance = None;
    assert!(tasks.begin_maintenance().is_none());
    drop(running);

    let background = tasks.begin_maintenance().unwrap();
    let read = tasks.hold_inspection(Path::new("another-game"));
    assert!(background.is_cancelled());
    lock_state(&tasks.state).maintenance = None;
    assert!(tasks.begin_maintenance().is_none());
    drop(read);

    let background = tasks.begin_maintenance().unwrap();
    tasks.close();
    assert!(background.is_cancelled());
    assert!(tasks.begin_maintenance().is_none());
}

#[tokio::test]
async fn a_running_game_record_defers_maintenance_across_launcher_sessions() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    assert!(games_idle(&data).await);
    let _guard =
        axlauncher_storage::lock_workspace(&data, axlauncher_storage::WorkspaceAccess::Shared)
            .unwrap();
    axlauncher_storage::record_workspace_game(&data, std::process::id()).unwrap();
    assert!(!games_idle(&data).await);
}
