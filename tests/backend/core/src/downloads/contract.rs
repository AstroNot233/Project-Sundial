// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_event::{BusConfig, EventBus};

use super::*;

#[tokio::test]
async fn cancellation_cannot_interrupt_publish_and_finished_history_can_be_cleared() {
    let center = center();
    let owner = begin(&center);
    let id = owner.id();
    owner.stages().stage(StageKind::ContentFiles).start();
    assert!(owner.stages().begin_commit());
    assert!(!center.cancel(id));
    owner.finish(TaskOutcome::Completed);
    let (_, snapshot) = center.snapshot();
    let task = snapshot.first().unwrap();
    assert_eq!(task.state(), TaskState::Completed);
    assert_eq!(task.stages().first().unwrap().state(), StageState::Done);
    center.clear_finished();
    assert!(center.snapshot().1.is_empty());
}

#[tokio::test]
async fn shutdown_cancels_work_and_rejects_new_tasks() {
    let center = center();
    let owner = begin(&center);
    center.close();
    assert!(owner.cancellation().is_cancelled());
    assert!(
        center
            .begin(DownloadTaskKind::CatalogFile, "Catalog download", &[])
            .is_err()
    );
    drop(owner);
    assert_eq!(
        center.snapshot().1.first().unwrap().state(),
        TaskState::Cancelled
    );
}

#[tokio::test]
async fn dropping_an_unfinished_owner_marks_its_task_failed() {
    let center = center();
    drop(begin(&center));
    assert_eq!(
        center.snapshot().1.first().unwrap().state(),
        TaskState::Failed
    );
}

fn center() -> DownloadCenter {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    DownloadCenter::new(bus, &tokio::runtime::Handle::current())
}

fn begin(center: &DownloadCenter) -> TaskOwner {
    center
        .begin(
            DownloadTaskKind::CatalogFile,
            "Probe",
            &[StageKind::ContentFiles],
        )
        .unwrap()
}

#[tokio::test]
async fn a_pending_import_can_resume_with_the_same_task_after_skipping_files() {
    let center = center();
    let owner = center
        .begin(
            DownloadTaskKind::Modpack,
            "Pack",
            &[StageKind::ManualFiles, StageKind::Publish],
        )
        .unwrap();
    let id = owner.id();
    let stages = owner.stages();
    let manual = stages.stage(StageKind::ManualFiles);
    manual.start();
    assert!(owner.needs_action(NeedsAction::ManualFiles { count: 2 }));
    assert_eq!(
        center.snapshot().1[0].state(),
        TaskState::NeedsAction(NeedsAction::ManualFiles { count: 2 })
    );
    manual.skip();
    owner.resume();
    assert!(stages.begin_commit());
    stages.stage(StageKind::Publish).start();
    owner.finish(TaskOutcome::Completed);
    let (_, tasks) = center.snapshot();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id(), id);
    assert_eq!(tasks[0].stages()[0].state(), StageState::Skipped);
    assert_eq!(tasks[0].state(), TaskState::Completed);
}
