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
    let read = tasks.hold_inspection(Path::new("another-game")).unwrap();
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
async fn a_running_game_marker_defers_maintenance_across_launcher_sessions() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    assert!(games_idle(&data).await.unwrap());
    let _guard =
        axlauncher_storage::lock_workspace(&data, axlauncher_storage::WorkspaceAccess::Shared)
            .unwrap();
    let marker = axlauncher_storage::GameMarker::new(&data, uuid::Uuid::new_v4());
    let _child = crate::marked_child::MarkedChild::spawn(&marker.jvm_argument());
    let instance = super::super::super::tests::fixture(&data);
    let mut queue = Queue::from([Position::new(instance.clone())]);
    let result = maintain_batch(
        &data,
        |_| panic!("queued work already exists"),
        &mut queue,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert!(result.is_none());
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].instance, instance);
    assert_eq!(queue[0].offset, 0);
}

#[test]
fn a_timed_out_batch_gets_one_prompt_retry_before_the_queue_advances() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = super::super::super::tests::fixture(&data);
    let mut queue = Queue::new();
    Position::new(instance).reschedule(Some(RemoteCoverage::TimedOut), true, &mut queue);
    let retry = queue.pop_front().unwrap();
    assert_eq!(retry.offset, 0);
    retry.reschedule(Some(RemoteCoverage::TimedOut), true, &mut queue);
    assert_eq!(queue[0].offset, HASHES_PER_BATCH);
    assert!(!queue[0].retried);
}
