// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    fs,
    time::{Duration, Instant},
};

use axlauncher_core::desktop::{
    bootstrap::{content_client, load_startup_with_events, modpack_client},
    events::{DesktopEvents, DesktopLifecycle},
};
use axlauncher_storage::DataDir;
use axlauncher_ui::{
    AnyWindowHandle, ElementId, Palette, WindowOptions, accessibility_snapshots, kit,
};
use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::Startup;

#[test]
fn creation_shows_the_directory_controls_before_any_roots_are_registered() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let app = TestAppContext::single();
    let options = SettingsSnapshot::download_options(None);
    let (handle, form) = app.update(|cx| {
        kit::init(cx);
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| ProfileCreation::new(true, options, lifecycle.events(), window, cx))
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.run_until_parked();
    let (snapshots, default) = window.update(|window, cx| {
        window.draw(cx).clear(cx);
        (
            accessibility_snapshots(window),
            form.read(cx).destination.selected(cx),
        )
    });
    app.quit();
    assert!(default.is_none(), "the workspace is selected by default");
    for id in ["new-profile-destination", "new-profile-browse-directory"] {
        let id = ElementId::from(id);
        assert!(snapshots.iter().any(|node| node.path().contains(&id)));
    }
}

#[test]
fn a_directory_added_from_creation_is_registered_and_selected() {
    let fixture = Fixture::new();
    let directory = fixture.scratch.path().join("external");
    fs::create_dir(&directory).unwrap();
    fixture.choose(directory);
    let selected = fixture.wait_for_directory_edit();
    let selected = selected.expect("the registered Minecraft directory is selected");
    assert!(selected.path().ends_with("external"));
    fixture.app.update(|cx| {
        let view = fixture.root.read(cx);
        assert!(
            view.settings
                .as_ref()
                .unwrap()
                .minecraft_roots()
                .any(|root| root == &selected)
        );
    });
    fixture.app.quit();
}

struct Fixture {
    app: TestAppContext,
    window: AnyWindowHandle,
    root: Entity<RootView>,
    paths: DataRoot,
    _lifecycle: DesktopLifecycle,
    scratch: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let data = DataDir::isolated(scratch.path().join("data")).unwrap();
        let lifecycle = DesktopLifecycle::start().unwrap();
        let app = TestAppContext::single();
        let (window, root) = desktop_window(&app, &data, lifecycle.events());
        Self {
            app,
            window,
            root,
            paths: data.into(),
            _lifecycle: lifecycle,
            scratch,
        }
    }

    fn choose(&self, directory: PathBuf) {
        let mut window = VisualTestContext::from_window(self.window, &self.app);
        window.update(|window, cx| {
            submit_choice(&self.root, self.paths.clone(), directory, window, cx)
        });
    }

    fn wait_for_directory_edit(&self) -> Option<MinecraftRoot> {
        wait_for_edit(&self.app, &self.root)
    }
}

fn submit_choice(
    root: &Entity<RootView>,
    paths: DataRoot,
    directory: PathBuf,
    window: &mut Window,
    cx: &mut axlauncher_ui::App,
) {
    root.update(cx, |view, cx| {
        view.set_creation_directory_editing(true, cx);
        view.finish_creation_directory_choice(paths, Ok(Some(directory)), window, cx);
    });
}

fn wait_for_edit(app: &TestAppContext, root: &Entity<RootView>) -> Option<MinecraftRoot> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.run_until_parked();
        let (editing, selected) = app.update(|cx| {
            let form = root.read(cx).profile_creation.read(cx);
            (form.directory_editing, form.destination.selected(cx))
        });
        if !editing {
            return selected;
        }
        assert!(
            Instant::now() < deadline,
            "directory registration did not settle"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn desktop_window(
    app: &TestAppContext,
    data: &DataDir,
    events: DesktopEvents,
) -> (AnyWindowHandle, Entity<RootView>) {
    let (loaded, settings) = load_startup_with_events(data.clone(), &events);
    let startup = Startup {
        palette: Palette::Dark,
        instances: crate::scan_instances(Some(data), loaded.settings.as_ref()),
        loaded,
        settings,
        modpacks: modpack_client(&events),
        content: content_client(&events),
        events,
    };
    app.update(|cx| {
        kit::init(cx);
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| RootView::new(startup, window, cx))
        })
        .unwrap()
    })
}
