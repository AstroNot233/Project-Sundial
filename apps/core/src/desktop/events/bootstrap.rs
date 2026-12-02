// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop process bootstrap: logging, the event lifecycle and startup state.

use std::io;

use axlauncher_observability::ShutdownReport;
use axlauncher_state::profile::{ProfileDiscovery, discover};
use axlauncher_state::{SettingsData, SettingsOrigin, load_settings};
use axlauncher_storage::{DataDir, DataPath};

use super::{DesktopEventStartupError, DesktopEvents, DesktopLifecycle, Stage, StageStatus};

/// The resolved launcher data directory passed through the bootstrap boundary.
pub type DataDirectory = DataDir;

/// Settings, paths and the event context resolved before the window opens.
pub struct StartupState {
    pub paths: Option<DataDir>,
    pub settings: Option<SettingsData>,
    pub origin: Option<SettingsOrigin>,
    pub notice: Option<String>,
}

/// Everything the frontend needs from a completed desktop bootstrap.
pub struct StartupSnapshot {
    pub state: StartupState,
    pub profiles: ProfileDiscovery,
    pub events: DesktopEvents,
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
pub fn load_startup(paths: DataDir) -> StartupState {
    let (settings, origin, notice) = match load_settings(paths.path(DataPath::Root)) {
        Ok(loaded) => (Some(loaded.data), Some(loaded.origin), None),
        Err(error) => (None, None, Some(error.to_string())),
    };
    StartupState {
        paths: Some(paths),
        settings,
        origin,
        notice,
    }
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
            observe_config(lifecycle, settings_status(state.origin.as_ref()));
            state
        }
        Err(error) => {
            observe_config(lifecycle, StageStatus::Failed);
            StartupState {
                paths: None,
                settings: None,
                origin: None,
                notice: Some(error.to_string()),
            }
        }
    };
    let profiles = state
        .paths
        .as_ref()
        .map_or_else(ProfileDiscovery::default, |paths| {
            discover(paths.path(DataPath::Profiles))
        });
    let (storage, account) = match state.paths {
        None => (StageStatus::Failed, StageStatus::Unavailable),
        Some(_) if !profiles.issues.is_empty() => (StageStatus::Partial, StageStatus::Deferred),
        Some(_) => (StageStatus::Ready, StageStatus::Deferred),
    };
    lifecycle.observe(Stage::Storage, storage);
    lifecycle.observe(Stage::Identity, account);
    lifecycle.observe(Stage::Accounts, account);
    lifecycle.observe(Stage::ContentProviders, StageStatus::Deferred);
    StartupSnapshot {
        state,
        profiles,
        events: lifecycle.events(),
    }
}

fn observe_config(lifecycle: &mut DesktopLifecycle, status: StageStatus) {
    lifecycle.observe(Stage::Config, status);
    lifecycle.observe(Stage::Secrets, StageStatus::Deferred);
}

fn settings_status(origin: Option<&SettingsOrigin>) -> StageStatus {
    match origin {
        None => StageStatus::Failed,
        Some(SettingsOrigin::Quarantined { .. } | SettingsOrigin::ReadOnlyOtherSchema { .. }) => {
            StageStatus::Partial
        }
        Some(SettingsOrigin::Created | SettingsOrigin::Stored) => StageStatus::Ready,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/events/bootstrap.rs"]
mod tests;
