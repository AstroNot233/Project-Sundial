// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::downloads::{DownloadTaskKind, StageKind, TaskOutcome};
use axlauncher_core::desktop::events::DesktopLifecycle;
use axlauncher_ui::{WindowOptions, kit};
use gpui::TestAppContext;

use super::*;

#[test]
fn opening_downloads_projects_existing_tasks_and_can_cancel_a_running_task() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let owner = events
        .download_center()
        .begin(
            DownloadTaskKind::Diagnostic,
            "Probe",
            &[StageKind::ContentFiles],
        )
        .unwrap();
    let id = owner.id();
    let app = TestAppContext::single();
    let (_, panel) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| DownloadsPanel::new(&events, cx))
        })
        .unwrap()
    });
    app.update(|cx| {
        panel.update(cx, |view, cx| {
            view.set_visible(true, cx);
            assert_eq!(view.tasks.first().unwrap().id(), id);
            view.cancel_task(id, cx);
            assert!(view.tasks.first().unwrap().cancelling());
        })
    });
    assert!(owner.cancellation().is_cancelled());
    owner.finish(TaskOutcome::Cancelled);
    app.quit();
}
