// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::desktop::content::{
    Platform,
    tests::{DEADLINE, fixture},
};
use crate::desktop::events::DesktopLifecycle;

#[test]
fn project_refreshes_coalesce_per_instance_and_cancel_for_directory_mutation() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let content = crate::desktop::bootstrap::content_client(&events).bind(data.clone());
    let tasks = events.content_tasks();
    let permit = tasks
        .active
        .try_acquire_many(super::super::MAX_ACTIVE_REFRESHES as u32)
        .unwrap();
    let first = fixture(&data);
    let second = fixture(&data);
    let project = ProjectRef::new(Platform::Modrinth, "project");
    let first_ticket = content.force_refresh_project(&first, &project).unwrap();
    assert_eq!(
        content.force_refresh_project(&first, &project).unwrap(),
        first_ticket
    );
    assert_ne!(
        content.force_refresh_project(&second, &project).unwrap(),
        first_ticket
    );
    let release = tasks.release(first.directory(), DEADLINE).unwrap();
    assert_eq!(
        content.force_refresh_project(&first, &project),
        Err(RefreshError::Busy)
    );
    assert!(!tasks.state.lock().unwrap().refreshing(first.directory()));
    assert!(tasks.state.lock().unwrap().refreshing(second.directory()));
    drop(release);
    let hold = tasks.admit_operation(first.directory()).unwrap();
    assert_eq!(
        content.force_refresh_project(&first, &project),
        Err(RefreshError::Busy)
    );
    drop(hold);
    drop(permit);
}
