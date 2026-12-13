// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU32;

use axlauncher_core::desktop::bootstrap::{DataRootRequest, load_data_root};
use axlauncher_core::desktop::events::DesktopLifecycle;
use axlauncher_core::desktop::events::EventView;
use axlauncher_core::desktop::settings::{
    DownloadSource, SettingsClient, SettingsCommitted, SettingsReply, SettingsRequest,
    SourcePreference, ThemeChoice,
};
use axlauncher_scheduler::Reply;
use axlauncher_storage::{DataDir, canonical_game_path};
use axlauncher_ui::{AppContext, Entity, Palette, WindowOptions, kit};
use gpui::{TestAppContext, VisualTestContext};

use crate::{Startup, test_tempfile};

use super::RootView;

fn reply(reply: SettingsReply) -> Result<Option<EventView<SettingsCommitted>>, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?
        .block_on(reply)
        .map_err(|error| error.to_string())
}

#[test]
fn settings_replies_project_only_new_commits_from_the_active_scope() {
    let root = test_tempfile::tempdir().unwrap();
    let data = installed_data(root.path());
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let (loaded, settings) =
        axlauncher_core::desktop::bootstrap::load_startup_with_events(data.clone(), &events);
    let client = settings.as_ref().unwrap().clone();
    let startup = Startup {
        palette: Palette::Dark,
        instances: crate::scan_instances(Some(&data), loaded.settings.as_ref()),
        loaded,
        events: events.clone(),
        settings,
        modpacks: axlauncher_core::desktop::bootstrap::modpack_client(&events),
        content: axlauncher_core::desktop::bootstrap::content_client(&events),
    };
    let app = TestAppContext::single();
    let (handle, view) = app.update(|cx| {
        kit::init(cx);
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| RootView::new(startup, window, cx))
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    let workspace = root.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    let expected_workspace = canonical_game_path(&workspace).unwrap();
    let (older, newer) = settings_commits(&client, workspace);
    let foreign = foreign_settings_commit(root.path(), &events);
    for commit in [
        Some(newer.clone()),
        Some(older),
        Some(newer),
        None,
        Some(foreign),
    ] {
        project_settings_reply(&mut window, &view, commit);
        app.run_until_parked();
        app.read(|cx| {
            let view = view.read(cx);
            let settings = view.settings.as_ref().unwrap();
            assert_eq!(view.theme, ThemeChoice::Light);
            assert_eq!(
                settings.pending_workspace().unwrap().to(),
                expected_workspace
            );
            assert!(settings.service_sources().fallen_proxy());
        });
    }
    app.quit();
}

fn installed_data(root: &std::path::Path) -> DataDir {
    let config = root.join("config");
    DataDir::from_resolved_roots(
        axlauncher_storage::RunMode::Installed,
        config.clone(),
        config.join(".axolotl"),
        config.join("cache"),
        root.join("tmp"),
    )
    .unwrap()
}

fn foreign_settings_commit(
    root: &std::path::Path,
    events: &axlauncher_core::desktop::events::DesktopEvents,
) -> EventView<SettingsCommitted> {
    let foreign = DataDir::isolated(root.join("other")).unwrap();
    let (_, foreign) =
        axlauncher_core::desktop::bootstrap::load_startup_with_events(foreign, events);
    reply(
        foreign
            .unwrap()
            .submit(SettingsRequest::Theme(ThemeChoice::Light)),
    )
    .unwrap()
    .unwrap()
}

fn project_settings_reply(
    window: &mut VisualTestContext,
    view: &Entity<RootView>,
    commit: Option<EventView<SettingsCommitted>>,
) {
    window.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.submit_settings(
                "settings-test",
                Reply::ready(Ok(commit)),
                RootView::apply_source_save,
                window,
                cx,
            );
        });
    });
}

fn settings_commits(
    client: &SettingsClient,
    workspace: std::path::PathBuf,
) -> (EventView<SettingsCommitted>, EventView<SettingsCommitted>) {
    let theme = client.submit(SettingsRequest::Theme(ThemeChoice::Light));
    let first = client.submit(SettingsRequest::Workspace(Some(workspace)));
    reply(theme).unwrap();
    let second = client.submit(SettingsRequest::FallenProxy(true));
    (
        reply(first).unwrap().unwrap(),
        reply(second).unwrap().unwrap(),
    )
}

#[test]
fn a_reload_retries_when_a_newer_settings_commit_was_already_rendered() {
    use axlauncher_state::profile::{self, Game};

    let root = test_tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let (startup, lifecycle) = axlauncher_core::host_bootstrap::start(Ok(data)).unwrap();
    let events = lifecycle.events();
    let paths = startup.state.paths.clone().unwrap();
    let request = DataRootRequest::Reload(paths.clone());
    let stale = futures::executor::block_on(load_data_root(&events, request.clone())).unwrap();
    let commit = reply(
        startup
            .settings
            .as_ref()
            .unwrap()
            .submit(SettingsRequest::Theme(ThemeChoice::Light)),
    )
    .unwrap()
    .unwrap();
    let added = profile::create(
        paths.profiles(),
        "Added during reload",
        Game::new("1.21.11"),
    )
    .unwrap();
    let app = TestAppContext::single();
    let (handle, view) = app.update(|cx| {
        kit::init(cx);
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| RootView::new(Startup::from_snapshot(startup), window, cx))
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.apply_settings_commit(Some(&commit), window, cx);
            view.finish_data_root(request, Ok(stale), window, cx);
        })
    });
    wait_for_reload(&app, &view, &added);
    app.read(|cx| {
        let view = view.read(cx);
        assert_eq!(view.theme, ThemeChoice::Light);
        let selected = view.instances.selected().unwrap();
        assert_eq!(selected.location().directory(), added);
    });
    app.quit();
}

fn wait_for_reload(app: &TestAppContext, view: &Entity<RootView>, directory: &std::path::Path) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        app.run_until_parked();
        let loaded = app.read(|cx| {
            view.read(cx)
                .instances
                .selected()
                .is_some_and(|selected| selected.location().directory() == directory)
        });
        if loaded {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "reload was not applied"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn preferences_are_saved_independently_and_reloaded_for_new_downloads() {
    let root = test_tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let (_, settings) = axlauncher_core::desktop::bootstrap::load_startup_with_events(
        data.clone(),
        &lifecycle.events(),
    );
    let settings = settings.unwrap();
    reply(settings.submit(SettingsRequest::DownloadLimits {
        connections: NonZeroU32::new(24).unwrap(),
        bytes_per_second: std::num::NonZeroU64::new(8192),
    }))
    .unwrap();
    let choices = [
        (
            DownloadSource::MinecraftMetadata,
            SourcePreference::MirrorPreferred,
        ),
        (
            DownloadSource::MinecraftFiles,
            SourcePreference::OfficialOnly,
        ),
        (
            DownloadSource::MavenCentral,
            SourcePreference::MirrorPreferred,
        ),
    ];
    for (source, preference) in choices {
        reply(settings.submit(SettingsRequest::DownloadSource(source, preference))).unwrap();
    }

    let saved = SettingsClient::load(&data).unwrap();
    for (source, preference) in choices {
        assert_eq!(saved.service_sources().preference(source), preference);
    }
    assert_eq!(saved.download_connections().get(), 24);
}
