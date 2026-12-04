// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[cfg(feature = "dev-tools")]
use axlauncher_core::desktop::downloads::debug;
use axlauncher_core::desktop::events::DesktopLifecycle;
use axlauncher_core::desktop::installation::{InstallRequest, InstallTarget};
use axlauncher_core::desktop::settings::SettingsSnapshot;
use axlauncher_state::profile::Game;
use axlauncher_storage::DataDir;
use axlauncher_ui::{WindowOptions, kit};
use gpui::TestAppContext;

use super::*;

#[test]
fn opening_downloads_projects_finished_production_installs_without_restarting_them() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let target = InstallTarget::for_game(&Game::new("1.21.11")).unwrap();
    let request = InstallRequest::new(
        &data,
        target,
        SettingsSnapshot::download_options(None),
        &events,
    )
    .unwrap();
    assert!(request.install(root.path()).is_err());
    let app = TestAppContext::single();
    let panel = open_panel(&app, &events);
    app.update(|cx| panel.update(cx, observe_finished_task));
    app.quit();
}

fn observe_finished_task(view: &mut DownloadsPanel, cx: &mut Context<'_, DownloadsPanel>) {
    view.set_visible(true, cx);
    let task = view.tasks.first().unwrap();
    assert_eq!(task.state(), TaskState::Failed);
    assert!(!task.cancellable());
    view.cancel_task(task.id(), cx);
    assert_eq!(view.tasks.first().unwrap().state(), TaskState::Failed);
}

#[cfg(feature = "dev-tools")]
#[test]
fn opening_downloads_projects_existing_tasks_and_can_cancel_a_running_task() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap().into();
    let center = events.download_center();
    let (id, transfer) = debug::probe(
        &center,
        &data,
        &SettingsSnapshot::download_options(None),
        "Probe",
        "http://127.0.0.1:1/file".into(),
    )
    .unwrap();
    let app = TestAppContext::single();
    let panel = open_panel(&app, &events);
    app.update(|cx| {
        panel.update(cx, |view, cx| {
            view.set_visible(true, cx);
            assert_eq!(view.tasks.first().unwrap().id(), id);
            view.cancel_task(id, cx);
            assert!(view.tasks.first().unwrap().cancelling());
        })
    });
    assert!(matches!(transfer(), Err(debug::ProbeError::Cancelled)));
    assert_eq!(
        center.snapshot().1.first().unwrap().state(),
        TaskState::Cancelled
    );
    app.quit();
}

fn open_panel(
    app: &TestAppContext,
    events: &DesktopEvents,
) -> axlauncher_ui::Entity<DownloadsPanel> {
    app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| DownloadsPanel::new(events, cx))
        })
        .unwrap()
        .1
    })
}
