// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Axolotl Launcher desktop views and window wiring.
//!
//! This crate owns the root view platform shells open, and is the only crate
//! that combines `axlauncher_core` with `axlauncher_ui`. State lives here in
//! GPUI entities; components stay stateless recipes.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread::JoinHandle;

use axlauncher_core::BRAND_NAME;
use axlauncher_core::desktop::bootstrap::StartupSnapshot;
use axlauncher_core::desktop::events::{DesktopEvents, DesktopLifecycle, Stage, StageStatus};
use axlauncher_core::desktop::instance_model::{InstanceDiscovery, InstanceRoot, discover_roots};
use axlauncher_core::desktop::modpacks::ModpackClient;
use axlauncher_core::desktop::settings::{
    SETTINGS_SCHEMA_VERSION, SettingsClient, SettingsOriginView, SettingsSnapshot, ThemeChoice,
};
use axlauncher_core::storage::DataDir;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{Bounds, Palette, TitlebarOptions, WindowBounds, WindowOptions, kit, px, size};

use crate::i18n::tr;

mod content_debug;
mod discover;
mod event_subscriptions;
mod file_picker;
mod i18n;
mod installation_progress;
mod installations;
mod launches;
mod modpacks;
mod panel;
mod project_content;
mod ui_scheduler;

use panel::RootView;

// Cargo Shear scans imports inside the crate but misses the mirrored tests.
#[cfg(test)]
use tempfile as test_tempfile;

const WINDOW_WIDTH: f32 = 1080.;
const WINDOW_HEIGHT: f32 = 820.;
const WINDOW_MIN_WIDTH: f32 = 720.;
const WINDOW_MIN_HEIGHT: f32 = 560.;
const APP_ID: &str = "com.axolotl.axlauncher";

pub(crate) use axlauncher_core::desktop::bootstrap::StartupState as Loaded;

pub(crate) fn scan_instances(
    paths: Option<&DataDir>,
    settings: Option<&SettingsSnapshot>,
) -> Vec<(InstanceRoot, InstanceDiscovery)> {
    discover_roots(paths, SettingsSnapshot::instance_roots(settings))
}

pub(crate) struct Startup {
    pub(crate) palette: Palette,
    pub(crate) loaded: Loaded,
    pub(crate) instances: Vec<(InstanceRoot, InstanceDiscovery)>,
    pub(crate) events: DesktopEvents,
    pub(crate) settings: Option<SettingsClient>,
    pub(crate) modpacks: ModpackClient,
}

impl Startup {
    fn from_snapshot(snapshot: StartupSnapshot) -> Self {
        let palette = snapshot
            .state
            .settings
            .as_ref()
            .map(|settings| palette_for(settings.theme()))
            .unwrap_or(Palette::Dark);
        Self {
            palette,
            loaded: snapshot.state,
            instances: snapshot.instances,
            events: snapshot.events,
            settings: snapshot.settings,
            modpacks: snapshot.modpacks,
        }
    }
}

/// Opens the Axolotl Launcher window and runs the GPUI event loop.
///
/// The host initializes logging, the event bus and the startup snapshot. This
/// function owns GPUI state and window execution only.
pub fn run(
    snapshot: StartupSnapshot,
    lifecycle: Rc<RefCell<DesktopLifecycle>>,
    shutdown: Rc<Cell<Option<JoinHandle<()>>>>,
    flush_logs: impl Fn() + 'static,
) {
    let startup = Startup::from_snapshot(snapshot);
    let flush_logs: Rc<dyn Fn()> = Rc::new(flush_logs);
    let running = Rc::clone(&lifecycle);
    let on_quit = Rc::clone(&shutdown);
    let window_flush = Rc::clone(&flush_logs);

    kit::application()
        .with_assets(kit::assets::Assets)
        .run(move |cx| {
            let stopping = Rc::clone(&running);
            let quit_flush = Rc::clone(&flush_logs);
            cx.on_app_quit(move |cx| stop_workers(cx, &stopping, &on_quit, &quit_flush))
                .detach();
            startup.palette.install(cx);
            i18n::set_language(
                startup
                    .loaded
                    .settings
                    .as_ref()
                    .map(|settings| settings.launcher_language())
                    .unwrap_or_default(),
                cx,
            );
            open_main_window(cx, startup, &running, &window_flush);
        });
}

/// AppKit may exit without returning from the event loop. Hide the UI before its final wait.
fn stop_workers(
    cx: &kit::App,
    lifecycle: &RefCell<DesktopLifecycle>,
    shutdown: &Cell<Option<JoinHandle<()>>>,
    flush_logs: &Rc<dyn Fn()>,
) -> impl Future<Output = ()> + use<> {
    let reaper = lifecycle.borrow_mut().begin_shutdown();
    let native_quit = if cfg!(target_os = "macos") {
        cx.hide();
        reaper
    } else {
        if let Some(reaper) = reaper {
            shutdown.set(Some(reaper));
        }
        None
    };
    let flush_logs = Rc::clone(flush_logs);
    async move {
        if let Some(reaper) = native_quit {
            finish_app_exit(Some(reaper), || flush_logs());
        }
    }
}

fn wait_for_workers(reaper: JoinHandle<()>) {
    if reaper.join().is_err() {
        tracing::error!("desktop shutdown reaper panicked");
    }
}

fn finish_app_exit(reaper: Option<JoinHandle<()>>, shutdown_logs: impl FnOnce()) {
    if let Some(reaper) = reaper {
        wait_for_workers(reaper);
    }
    tracing::info!("desktop workers stopped");
    shutdown_logs();
}

fn open_main_window(
    cx: &mut kit::App,
    startup: Startup,
    lifecycle: &RefCell<DesktopLifecycle>,
    flush_logs: &Rc<dyn Fn()>,
) {
    let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);

    let window = kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(WINDOW_MIN_WIDTH), px(WINDOW_MIN_HEIGHT))),
            titlebar: Some(TitlebarOptions {
                title: Some(BRAND_NAME.into()),
                ..Default::default()
            }),
            app_id: Some(APP_ID.to_owned()),
            #[cfg(target_os = "linux")]
            icon: Some(axlauncher_ui::application_icon()),
            ..Default::default()
        },
        cx,
        move |window, cx| cx.new(|cx| RootView::new(startup, window, cx)),
    );
    let mut lifecycle = lifecycle.borrow_mut();
    if window.is_ok() {
        lifecycle.observe(Stage::Ready, StageStatus::Ready);
    } else {
        lifecycle.observe(Stage::Ready, StageStatus::Failed);
        if let Some(reaper) = lifecycle.begin_shutdown() {
            tracing::error!("failed to open the Axolotl Launcher window");
            finish_app_exit(Some(reaper), || flush_logs());
        }
    }
    window.expect("failed to open the Axolotl Launcher window");
}

/// Reads settings and binds their command client before the view adopts the
/// selected directories.
pub(crate) fn load_at(paths: DataDir, events: &DesktopEvents) -> (Loaded, Option<SettingsClient>) {
    axlauncher_core::desktop::bootstrap::load_startup_with_events(paths, events)
}

pub(crate) fn palette_for(theme: ThemeChoice) -> Palette {
    match theme {
        ThemeChoice::Dark => Palette::Dark,
        ThemeChoice::Light => Palette::Light,
    }
}

/// Text for the one settings outcome a user needs to know about at startup.
pub(crate) fn settings_notice(origin: &SettingsOriginView, cx: &kit::App) -> Option<String> {
    match origin {
        SettingsOriginView::Created | SettingsOriginView::Stored => None,
        SettingsOriginView::Quarantined { path } => Some(i18n::interpolate(
            tr(cx, "settings.notice.quarantined"),
            &[("path", &path.display().to_string())],
        )),
        SettingsOriginView::ReadOnlyOtherSchema { found } => Some(i18n::interpolate(
            tr(cx, "settings.notice.read-only"),
            &[
                ("found", &found.to_string()),
                ("supported", &SETTINGS_SCHEMA_VERSION.to_string()),
            ],
        )),
    }
}

/// A short description of where the loaded settings came from.
pub(crate) fn describe_origin(origin: &SettingsOriginView, cx: &kit::App) -> String {
    match origin {
        SettingsOriginView::Created => tr(cx, "settings.origin.created").to_string(),
        SettingsOriginView::Stored => tr(cx, "settings.origin.stored").to_string(),
        SettingsOriginView::Quarantined { path } => i18n::interpolate(
            tr(cx, "settings.origin.quarantined"),
            &[("path", &path.display().to_string())],
        ),
        SettingsOriginView::ReadOnlyOtherSchema { found } => i18n::interpolate(
            tr(cx, "settings.origin.read-only"),
            &[("schema", &found.to_string())],
        ),
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/frontend/src/lib.rs"]
mod tests;
