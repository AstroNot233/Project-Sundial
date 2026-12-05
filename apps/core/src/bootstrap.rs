// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop process bootstrap: logging, the event lifecycle and startup state.

use std::io;
use std::num::{NonZeroU16, NonZeroU64};
use std::path::PathBuf;
use std::time::Duration;

use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase,
};
use axlauncher_observability::ShutdownReport;
use axlauncher_scheduler_backend::{Reply, SchedulerError};
use axlauncher_storage::{DataDir, DataPath, Directory};

use super::content::ContentClient;
pub use super::data::DataRoot;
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
    pub paths: Option<DataRoot>,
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
    pub content: ContentClient,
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
    if let Err(error) = axlauncher_content_names::NameIndex::embedded(&paths) {
        tracing::warn!(%error, "could not prepare the content names cache");
    }
    StartupState {
        paths: Some(paths.into()),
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
    let client = state
        .paths
        .clone()
        .map(|paths| SettingsClient::new(paths.0, events));
    (state, client)
}

/// Reads the settings and instance trees for one requested data root.
#[derive(Clone)]
pub enum DataRootRequest {
    Reload(DataRoot),
    Select {
        previous: Option<DataRoot>,
        root: PathBuf,
    },
}

pub struct LoadedDataRoot {
    state: StartupState,
    settings: SettingsClient,
    instances: Vec<(InstanceRoot, InstanceDiscovery)>,
    state_version: Option<NonZeroU64>,
}

impl LoadedDataRoot {
    pub fn into_parts(
        self,
    ) -> (
        StartupState,
        SettingsClient,
        Vec<(InstanceRoot, InstanceDiscovery)>,
    ) {
        (self.state, self.settings, self.instances)
    }

    pub fn scope(&self) -> EventScope {
        self.settings.scope()
    }

    pub fn state_version(&self) -> Option<NonZeroU64> {
        self.state_version
    }

    /// Applies transfer settings when the caller accepts this root's snapshot.
    pub fn activate_network_settings(&self, events: &DesktopEvents) -> bool {
        activate_network_settings(events, &self.state, self.state_version)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DataRootError {
    #[error(transparent)]
    Directory(#[from] io::Error),
    #[error(transparent)]
    Scheduler(#[from] SchedulerError),
    #[error("{0}")]
    Settings(String),
}

impl EventPayload for DataRootRequest {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

/// Resolves the directory and reads its snapshot off the desktop event executor.
pub fn load_data_root(
    events: &DesktopEvents,
    request: DataRootRequest,
) -> Reply<LoadedDataRoot, DataRootError> {
    let path = match &request {
        DataRootRequest::Reload(data) => Ok(data.root().to_owned()),
        DataRootRequest::Select { root, .. } if root.as_os_str().is_empty() => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Enter a directory.",
        )),
        DataRootRequest::Select { root, .. } => std::path::absolute(root),
    };
    let scope = match path {
        Ok(path) => events.root_events(&path).scope().event_scope(),
        Err(error) => return Reply::ready(Err(error.into())),
    };
    let worker = events.clone();
    events.query(
        EventEnvelope::new(scope, EventOrigin::User, request),
        CallbackOptions::new("load-data-root", 0, Duration::from_secs(30)),
        move |request| async move {
            tokio::task::spawn_blocking(move || read_data_root(request, &worker))
                .await
                .map_err(io::Error::other)?
        },
    )
}

fn read_data_root(
    request: DataRootRequest,
    events: &DesktopEvents,
) -> Result<LoadedDataRoot, DataRootError> {
    let data = match request {
        DataRootRequest::Reload(data) => data.0,
        DataRootRequest::Select {
            previous: Some(mut data),
            root,
        } => {
            data.0.set_directory(Directory::AppData, Some(&root))?;
            data.0
        }
        DataRootRequest::Select {
            previous: None,
            root,
        } => DataDir::isolated(root)?,
    };
    let version = events
        .root_events(data.path(DataPath::Root))
        .state_version();
    let (state, settings) = load_startup_with_events(data, events);
    let snapshot = state.settings.as_ref().ok_or_else(|| {
        DataRootError::Settings(
            state
                .notice
                .clone()
                .unwrap_or_else(|| "Settings could not be loaded".into()),
        )
    })?;
    let instances = discover_roots(
        state.paths.as_ref().map(|data| &data.0),
        SettingsSnapshot::instance_roots(Some(snapshot)),
    );
    Ok(LoadedDataRoot {
        state,
        settings: settings.ok_or_else(|| io::Error::other("Missing settings client"))?,
        instances,
        state_version: version,
    })
}

/// Binds the modpack command surface to the desktop event context.
pub fn modpack_client(events: &DesktopEvents) -> ModpackClient {
    ModpackClient::new(events)
}

/// Provides the desktop content client for the running event context.
pub fn content_client(events: &DesktopEvents) -> ContentClient {
    ContentClient::new(events)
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
    let events = lifecycle.events();
    activate_network_settings(&events, &state, None);
    let instances = discover_roots(
        state.paths.as_ref().map(|data| &data.0),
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
    let settings = state
        .paths
        .clone()
        .map(|paths| SettingsClient::new(paths.0, &events));
    let modpacks = modpack_client(&events);
    let content = content_client(&events);
    StartupSnapshot {
        state,
        instances,
        events,
        settings,
        modpacks,
        content,
    }
}

fn activate_network_settings(
    events: &DesktopEvents,
    state: &StartupState,
    version: Option<NonZeroU64>,
) -> bool {
    let Some(paths) = &state.paths else {
        SettingsSnapshot::apply_network_settings(None);
        return true;
    };
    let root = events.root_events(paths.root());
    events.activate_network_settings(&root, version, || {
        SettingsSnapshot::apply_network_settings(state.settings.as_ref());
    })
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
