// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_scheduler_backend::Cancellation;

use crate::desktop::{
    downloads::{DownloadTaskKind, TaskState},
    events::DesktopLifecycle,
};

use super::*;
use crate::desktop::content::tests::fixture;

#[test]
fn cancellation_of_a_download_after_commit_begins_is_ignored() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let instance = fixture(&data);
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let downloads = events.download_center();
    let owner = PendingDownload::begin(
        &downloads,
        DownloadTaskKind::ContentUpgrade,
        &instance,
        Cancellation::default(),
        events.content_tasks(),
    )
    .unwrap();
    let task = downloads.snapshot().1[0].id();
    owner.begin_commit().unwrap();
    assert!(!downloads.cancel(task));
    owner.finish(Ok(OperationOutcome::Completed {
        succeeded: 1,
        failed: 0,
    }));
    assert_eq!(downloads.snapshot().1[0].state(), TaskState::Completed);
}
