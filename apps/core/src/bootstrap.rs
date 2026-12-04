// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop process bootstrap: logging, the event lifecycle and startup state.

use std::io;

use axlauncher_observability::ShutdownReport;
use axlauncher_storage::{DataDir, DataPath, Directory};

use super::events::{
    DesktopEventStartupError, DesktopEvents, DesktopLifecycle, Stage, StageStatus,
};
use super::instance_model::{InstanceDiscovery, InstanceRoot, discover_roots};
use super::modpacks::ModpackClient;
use super::settings::{SettingsClient, SettingsOriginView, SettingsSnapshot};

/// The resolved launcher data directory passed through the bootstrap boundary.
pub type DataDirectory = DataDir;

/// Settings, paths and the event context resolved before the window opens.
pub struct StartupState {
    pub paths: Option<DataDir>,
    pub settings: Option<SettingsSnapshot>,
    pub notice: Option<String>,
}

/// Everything the frontend needs from a completed desktop bootstrap.
pub struct StartupSnapshot {
    pub state: StartupState,
    pub instances: Vec<(InstanceRoot, InstanceDiscovery)>,
    pub events: DesktopEvents,
    pub settings: Option<SettingsClient>,
    pub modpacks: ModpackClient,
}

/// The launcher data directory selected by the environment.
pub fn data_dir_from_environment() -> io::Result<DataDir> {
    DataDir::from_environment()
}

/// Starts main-process file logging under the resolved data snapshot.
pub fn initialize_logging(paths: &io::Result<DataDir>) {
    let result = match paths {
        Ok(paths) => {
            axlauncher_observability::init_main_from_environment(paths.path(DataPath::Logs))
        }
        Err(error) => {
            eprintln!("Could not resolve the launcher data directory: {error}");
            axlauncher_observability::init_from_environment()
        }
    };
    if let Err(error) = result {
        eprintln!("Could not initialize logging: {error}");
    }
}

/// Flushes and joins the desktop file sink. Repeated calls are harmless.
pub fn shutdown_logging() -> bool {
    let report = axlauncher_observability::shutdown();
    finish_logging(report, false)
}

/// Flushes logging after the packaged smoke and requires an active file sink.
pub fn shutdown_logging_for_smoke() -> bool {
    let report = axlauncher_observability::shutdown();
    finish_logging(report, true)
}

fn finish_logging(report: Option<ShutdownReport>, require_sink: bool) -> bool {
    match report {
        Some(report) if report.timed_out => {
            eprintln!("axlauncher file logging: desktop shutdown timed out");
            false
        }
        Some(_) => true,
        None if require_sink => {
            eprintln!("axlauncher file logging: smoke mode started no file sink");
            false
        }
        None => true,
    }
}

/// Reads settings for a selected data root without observing lifecycle stages.
fn load_startup(mut paths: DataDir) -> StartupState {
    let (settings, mut notice) = match SettingsClient::load(&paths) {
        Ok(loaded) => (Some(loaded), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let workspace = settings.as_ref().and_then(SettingsSnapshot::workspace);
    if let Err(error) = paths.set_directory(Directory::Workspace, workspace) {
        notice = Some(match paths.set_directory(Directory::Workspace, None) {
            Ok(()) => {
                let name = workspace.map_or_else(String::new, |path| path.display().to_string());
                format!("Cannot use workspace {name}: {error}")
            }
            Err(reset) => reset.to_string(),
        });
    }
    StartupState {
        paths: Some(paths),
        settings,
        notice,
    }
}

/// Loads one data root and binds its settings command client to the desktop
/// event context. Core owns the client construction; the frontend receives
/// the typed command surface.
pub fn load_startup_with_events(
    paths: DataDir,
    events: &DesktopEvents,
) -> (StartupState, Option<SettingsClient>) {
    let state = load_startup(paths);
    SettingsSnapshot::apply_network_settings(state.settings.as_ref());
    let client = state
        .paths
        .clone()
        .map(|paths| SettingsClient::new(paths, events));
    (state, client)
}

/// Binds the modpack command surface to the desktop event context.
pub fn modpack_client(events: &DesktopEvents) -> ModpackClient {
    ModpackClient::new(events)
}

/// Starts the desktop event lifecycle and observes the startup stages.
pub fn start(
    paths: io::Result<DataDir>,
) -> Result<(StartupSnapshot, DesktopLifecycle), DesktopEventStartupError> {
    let mut lifecycle = DesktopLifecycle::start()?;
    let snapshot = initialize(&mut lifecycle, paths);
    Ok((snapshot, lifecycle))
}

fn initialize(lifecycle: &mut DesktopLifecycle, paths: io::Result<DataDir>) -> StartupSnapshot {
    let state = match paths {
        Ok(paths) => {
            let state = load_startup(paths);
            observe_config(
                lifecycle,
                settings_status(
                    state.settings.as_ref().map(SettingsSnapshot::origin),
                    state.notice.is_some(),
                ),
            );
            state
        }
        Err(error) => {
            observe_config(lifecycle, StageStatus::Failed);
            StartupState {
                paths: None,
                settings: None,
                notice: Some(error.to_string()),
            }
        }
    };
    SettingsSnapshot::apply_network_settings(state.settings.as_ref());
    let instances = discover_roots(
        state.paths.as_ref(),
        SettingsSnapshot::instance_roots(state.settings.as_ref()),
    );
    let (storage, account) = match state.paths {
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
    let events = lifecycle.events();
    let settings = state
        .paths
        .clone()
        .map(|paths| SettingsClient::new(paths, &events));
    let modpacks = modpack_client(&events);
    StartupSnapshot {
        state,
        instances,
        events,
        settings,
        modpacks,
    }
}

fn observe_config(lifecycle: &mut DesktopLifecycle, status: StageStatus) {
    lifecycle.observe(Stage::Config, status);
    lifecycle.observe(Stage::Secrets, StageStatus::Deferred);
}

fn settings_status(origin: Option<&SettingsOriginView>, has_notice: bool) -> StageStatus {
    match origin {
        None => StageStatus::Failed,
        Some(
            SettingsOriginView::Quarantined { .. } | SettingsOriginView::ReadOnlyOtherSchema { .. },
        ) => StageStatus::Partial,
        Some(_) if has_notice => StageStatus::Partial,
        Some(SettingsOriginView::Created | SettingsOriginView::Stored) => StageStatus::Ready,
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/core/src/bootstrap.rs"]
mod tests;
