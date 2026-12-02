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
use axlauncher_core::desktop::events::{
    DesktopEventStartupError, DesktopEvents, DesktopLifecycle, Stage, StageStatus,
};
use axlauncher_core::desktop::instance_model::{InstanceDiscovery, InstanceRoot, discover_root};
use axlauncher_core::state::{SettingsData, SettingsOrigin, ThemeChoice, load_settings};
use axlauncher_core::storage::{DataDir, DataPath, Directory};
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
mod logging;
mod modpacks;
mod panel;
mod project_content;

use panel::RootView;

// Cargo Shear scans imports inside the crate but misses the mirrored tests.
#[cfg(test)]
use tempfile as test_tempfile;

const WINDOW_WIDTH: f32 = 1080.;
const WINDOW_HEIGHT: f32 = 820.;
const WINDOW_MIN_WIDTH: f32 = 720.;
const WINDOW_MIN_HEIGHT: f32 = 560.;
const APP_ID: &str = "com.axolotl.axlauncher";

/// Settings and their origin for the selected data directory.
pub(crate) struct Loaded {
    pub(crate) paths: Option<DataDir>,
    pub(crate) settings: Option<SettingsData>,
    pub(crate) origin: Option<SettingsOrigin>,
    pub(crate) notice: Option<String>,
}

pub(crate) struct Startup {
    pub(crate) palette: Palette,
    pub(crate) loaded: Loaded,
    pub(crate) instances: Vec<(InstanceRoot, InstanceDiscovery)>,
    pub(crate) events: DesktopEvents,
}

pub use axlauncher_core::WorkerImages;
pub use axlauncher_core::observability;

impl Startup {
    fn load_from(paths: std::io::Result<DataDir>, lifecycle: &mut DesktopLifecycle) -> Self {
        let loaded = match paths {
            Ok(paths) => load_paths(paths, |configured| observe_config(lifecycle, configured)),
            Err(error) => {
                observe_config(lifecycle, StageStatus::Failed);
                Loaded {
                    paths: None,
                    settings: None,
                    origin: None,
                    notice: Some(error.to_string()),
                }
            }
        };
        let instances = scan_instances(loaded.paths.as_ref(), loaded.settings.as_ref());
        let (storage, account) = match loaded.paths {
            None => (StageStatus::Failed, StageStatus::Unavailable),
            Some(_)
                if instances
                    .iter()
                    .any(|(_, result)| !result.issues.is_empty()) =>
            {
                (StageStatus::Partial, StageStatus::Deferred)
            }
            Some(_) => (StageStatus::Ready, StageStatus::Deferred),
        };
        lifecycle.observe(Stage::Storage, storage);
        lifecycle.observe(Stage::Identity, account);
        lifecycle.observe(Stage::Accounts, account);
        lifecycle.observe(Stage::ContentProviders, StageStatus::Deferred);
        let palette = loaded
            .settings
            .as_ref()
            .map(|settings| palette_for(settings.theme()))
            .unwrap_or(Palette::Dark);
        Self {
            palette,
            loaded,
            instances,
            events: lifecycle.events(),
        }
    }
}

pub(crate) fn scan_instances(
    paths: Option<&DataDir>,
    settings: Option<&SettingsData>,
) -> Vec<(InstanceRoot, InstanceDiscovery)> {
    let Some(paths) = paths else {
        return Vec::new();
    };
    InstanceRoot::registered(settings)
        .map(|root| {
            let result = discover_root(paths, &root);
            (root, result)
        })
        .collect()
}

fn observe_config(lifecycle: &mut DesktopLifecycle, status: StageStatus) {
    lifecycle.observe(Stage::Config, status);
    lifecycle.observe(Stage::Secrets, StageStatus::Deferred);
}

/// Opens the Axolotl Launcher window and runs the GPUI event loop.
///
/// A platform shell calls this after ruling out worker mode.
pub fn run(images: WorkerImages) -> Result<(), DesktopEventStartupError> {
    let paths = DataDir::from_environment();
    logging::initialize(&paths);
    let result = run_with_paths(images, paths);
    if let Err(error) = &result {
        tracing::error!(error = %error, "launcher startup failed");
    }
    logging::shutdown();
    result
}

/// Runs the packaged main-process logging path without opening a window.
#[cfg(feature = "logging-smoke")]
pub fn run_logging_smoke() -> std::process::ExitCode {
    let paths = DataDir::from_environment();
    logging::initialize(&paths);
    tracing::info!(target: "axlauncher_core::smoke", "main file logging smoke started");
    tracing::info!(
        target: "axlauncher_frontend::smoke",
        "desktop module split is active"
    );
    tracing::info!(target: "axlauncher_core::smoke", "main file logging smoke stopped");
    let report = observability::shutdown();
    if report.is_some_and(|report| !report.timed_out) {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

fn run_with_paths(
    images: WorkerImages,
    paths: std::io::Result<DataDir>,
) -> Result<(), DesktopEventStartupError> {
    images.configure();
    let mut desktop = DesktopLifecycle::start()?;
    let startup = Startup::load_from(paths, &mut desktop);
    let lifecycle = Rc::new(RefCell::new(desktop));
    let running = Rc::clone(&lifecycle);
    let shutdown = Rc::new(Cell::new(None));
    let on_quit = Rc::clone(&shutdown);

    kit::application()
        .with_assets(kit::assets::Assets)
        .run(move |cx| {
            let stopping = Rc::clone(&running);
            cx.on_app_quit(move |cx| stop_workers(cx, &stopping, &on_quit))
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
            open_main_window(cx, startup, &running);
        });
    let reaper = shutdown
        .take()
        .or_else(|| lifecycle.borrow_mut().begin_shutdown());
    finish_app_exit(reaper, logging::shutdown);
    Ok(())
}

/// AppKit may exit without returning from the event loop. Hide the UI before its final wait.
fn stop_workers(
    cx: &kit::App,
    lifecycle: &RefCell<DesktopLifecycle>,
    shutdown: &Cell<Option<JoinHandle<()>>>,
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
    async move {
        if let Some(reaper) = native_quit {
            finish_app_exit(Some(reaper), logging::shutdown);
        }
    }
}

fn wait_for_workers(reaper: JoinHandle<()>) {
    reaper.join().expect("finish desktop shutdown");
}

fn finish_app_exit(reaper: Option<JoinHandle<()>>, shutdown_logs: impl FnOnce()) {
    if let Some(reaper) = reaper {
        wait_for_workers(reaper);
    }
    tracing::info!("desktop workers stopped");
    shutdown_logs();
}

fn open_main_window(cx: &mut kit::App, startup: Startup, lifecycle: &RefCell<DesktopLifecycle>) {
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
            finish_app_exit(Some(reaper), logging::shutdown);
        }
    }
    window.expect("failed to open the Axolotl Launcher window");
}

/// Reads settings before the view adopts the selected directories.
pub(crate) fn load_at(paths: DataDir) -> Loaded {
    load_paths(paths, |_| ())
}

fn load_paths(mut paths: DataDir, configured: impl FnOnce(StageStatus)) -> Loaded {
    let (settings, origin, mut notice) = match load_settings(paths.path(DataPath::Root)) {
        Ok(loaded) => (Some(loaded.data), Some(loaded.origin), None),
        Err(error) => (None, None, Some(error.to_string())),
    };
    let workspace = settings.as_ref().and_then(SettingsData::workspace);
    if let Err(error) = paths.set_directory(Directory::Workspace, workspace) {
        notice = Some(match paths.set_directory(Directory::Workspace, None) {
            Ok(()) => {
                let name = workspace.map_or_else(String::new, |path| path.display().to_string());
                format!("Cannot use workspace {name}: {error}")
            }
            Err(reset) => reset.to_string(),
        });
    }
    configured(match &origin {
        None => StageStatus::Failed,
        Some(SettingsOrigin::Quarantined { .. } | SettingsOrigin::ReadOnlyOtherSchema { .. }) => {
            StageStatus::Partial
        }
        Some(_) if notice.is_some() => StageStatus::Partial,
        Some(SettingsOrigin::Created | SettingsOrigin::Stored) => StageStatus::Ready,
    });

    Loaded {
        paths: Some(paths),
        settings,
        origin,
        notice,
    }
}

pub(crate) fn palette_for(theme: ThemeChoice) -> Palette {
    match theme {
        ThemeChoice::Dark => Palette::Dark,
        ThemeChoice::Light => Palette::Light,
    }
}

/// Text for the one settings outcome a user needs to know about at startup.
pub(crate) fn settings_notice(origin: &SettingsOrigin, cx: &kit::App) -> Option<String> {
    match origin {
        SettingsOrigin::Created | SettingsOrigin::Stored => None,
        SettingsOrigin::Quarantined { path } => Some(i18n::interpolate(
            tr(cx, "settings.notice.quarantined"),
            &[("path", &path.display().to_string())],
        )),
        SettingsOrigin::ReadOnlyOtherSchema { found } => Some(i18n::interpolate(
            tr(cx, "settings.notice.read-only"),
            &[
                ("found", &found.to_string()),
                (
                    "supported",
                    &axlauncher_core::state::SETTINGS_SCHEMA_VERSION.to_string(),
                ),
            ],
        )),
    }
}

/// A short description of where the loaded settings came from.
pub(crate) fn describe_origin(origin: &SettingsOrigin, cx: &kit::App) -> String {
    match origin {
        SettingsOrigin::Created => tr(cx, "settings.origin.created").to_string(),
        SettingsOrigin::Stored => tr(cx, "settings.origin.stored").to_string(),
        SettingsOrigin::Quarantined { path } => i18n::interpolate(
            tr(cx, "settings.origin.quarantined"),
            &[("path", &path.display().to_string())],
        ),
        SettingsOrigin::ReadOnlyOtherSchema { found } => i18n::interpolate(
            tr(cx, "settings.origin.read-only"),
            &[("schema", &found.to_string())],
        ),
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/frontend/src/lib.rs"]
mod tests;
