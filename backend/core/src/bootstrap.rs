// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop startup snapshots and data-root queries.

use std::io;
use std::num::{NonZeroU16, NonZeroU64};
use std::time::Duration;

use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase,
};
use axlauncher_scheduler_backend::{Reply, SchedulerError};
use axlauncher_storage::{DataDir, DataPath};

use super::content::ContentClient;
pub use super::data::DataRoot;
use super::events::{DesktopEvents, DesktopLifecycle, Stage, StageStatus};
use super::instance_model::{InstanceDiscovery, InstanceRoot, discover_roots};
use super::modpacks::ModpackClient;
use super::settings::{SettingsClient, SettingsOriginView, SettingsSnapshot, WorkspaceAction};
use super::workspace_relocation::WorkspaceRelocationClient;

#[path = "desktop/bootstrap/maintenance.rs"]
mod maintenance;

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
    pub relocation: Option<WorkspaceRelocationClient>,
}

/// Reads settings for a selected data root without observing lifecycle stages.
fn load_startup(paths: DataDir) -> StartupState {
    match load_startup_settings(&paths) {
        Ok(settings) => load_workspace(paths, settings),
        Err(error) => failed_startup(error),
    }
}

fn load_workspace(mut paths: DataDir, settings: SettingsSnapshot) -> StartupState {
    let workspace = settings.workspace();
    if let Err(error) = resolve_workspace(&mut paths, &settings) {
        let workspace = workspace.map_or_else(
            || "the default workspace".into(),
            |path| path.display().to_string(),
        );
        return StartupState {
            paths: None,
            settings: Some(settings),
            notice: Some(format!("Cannot open workspace {workspace}: {error}")),
        };
    }
    if let Err(error) = axlauncher_content_names::NameIndex::embedded(&paths) {
        tracing::warn!(%error, "could not prepare the content names cache");
    }
    StartupState {
        paths: Some(paths.into()),
        settings: Some(settings),
        notice: None,
    }
}

fn load_startup_settings(
    paths: &DataDir,
) -> Result<SettingsSnapshot, axlauncher_state::SettingsError> {
    let settings = axlauncher_state::load_settings(paths)?;
    let locations = axlauncher_state::locations::prepare_portable(
        paths,
        super::java::relocate_portable,
        |data, path, id, registered| {
            let others = registered
                .iter()
                .filter(|root| root.id() != id)
                .map(axlauncher_state::MinecraftRoot::path);
            axlauncher_minecraft_instances::validate_root(path, data, others).ok()
        },
    )
    .map_err(axlauncher_state::SettingsError::Locations)?;
    Ok(SettingsSnapshot::from_state(
        settings.data,
        settings.origin,
        locations,
    ))
}

fn resolve_workspace(paths: &mut DataDir, settings: &SettingsSnapshot) -> io::Result<()> {
    let selected = settings.workspace();
    paths.set_directory(axlauncher_storage::Directory::Workspace, selected)?;
    axlauncher_minecraft_instances::validate_workspace(
        paths,
        selected.is_some_and(|path| path != paths.path(DataPath::DefaultWorkspace)),
        settings
            .minecraft_roots()
            .map(axlauncher_state::MinecraftRoot::path),
    )?;
    axlauncher_storage::prepare_workspace(paths, selected)
}

/// Loads one data root and binds its settings command client to the desktop
/// event context. Core owns the client construction; the frontend receives
/// the typed command surface.
pub fn load_startup_with_events(
    paths: DataDir,
    events: &DesktopEvents,
) -> (StartupState, Option<SettingsClient>) {
    let state = load_startup(paths.clone());
    let data = state.paths.as_ref().map_or(paths, |root| root.0.clone());
    (state, Some(SettingsClient::new(data, events)))
}

/// Reads the settings and instance trees for one requested data root.
#[derive(Clone)]
pub enum DataRootRequest {
    Reload(DataRoot),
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
    let DataRootRequest::Reload(data) = &request;
    let scope = events.root_events(data.identity()).scope().event_scope();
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
    let DataRootRequest::Reload(data) = request;
    let data = data.0;
    let version = events.root_events(data.identity()).state_version();
    let (state, settings) = load_startup_with_events(data, events);
    if state.paths.is_none() {
        return Err(DataRootError::Settings(
            state
                .notice
                .unwrap_or_else(|| "Storage could not be opened".into()),
        ));
    }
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

pub(crate) fn initialize(
    lifecycle: &mut DesktopLifecycle,
    paths: io::Result<DataDir>,
) -> StartupSnapshot {
    let events = lifecycle.events();
    let paths = match paths {
        Ok(paths) => paths,
        Err(error) => return finish_startup(lifecycle, failed_startup(error), None),
    };
    let settings = match load_startup_settings(&paths) {
        Ok(settings) => settings,
        Err(error) => return finish_startup(lifecycle, failed_startup(error), Some(paths)),
    };
    let pending = settings.pending_workspace().cloned();
    let state = match pending {
        Some(pending) if pending.action() == WorkspaceAction::Switch => {
            match super::workspace_relocation::apply_switch(&paths, &pending) {
                Ok(()) => load_startup(paths.clone()),
                Err(error) => {
                    let mut state = load_workspace(paths.clone(), settings);
                    state.notice = Some(error.to_string());
                    state
                }
            }
        }
        Some(pending) => {
            observe_config(lifecycle, settings_status(Some(settings.origin())));
            let state = StartupState {
                paths: None,
                settings: Some(settings),
                notice: None,
            };
            let relocation = WorkspaceRelocationClient::new(paths, pending, events.clone());
            return StartupSnapshot {
                state,
                instances: Vec::new(),
                settings: None,
                modpacks: modpack_client(&events),
                content: content_client(&events),
                events,
                relocation: Some(relocation),
            };
        }
        None => load_workspace(paths.clone(), settings),
    };
    finish_startup(lifecycle, state, Some(paths))
}

fn failed_startup(error: impl std::fmt::Display) -> StartupState {
    StartupState {
        paths: None,
        settings: None,
        notice: Some(error.to_string()),
    }
}

/// Continues desktop startup after the pending move or cleanup has settled.
pub fn finish_relocation(
    lifecycle: &mut DesktopLifecycle,
    paths: DataDir,
    notice: Option<String>,
) -> StartupSnapshot {
    let mut state = load_startup(paths.clone());
    if state.notice.is_none() {
        state.notice = notice;
    }
    finish_startup(lifecycle, state, Some(paths))
}

fn finish_startup(
    lifecycle: &mut DesktopLifecycle,
    state: StartupState,
    paths: Option<DataDir>,
) -> StartupSnapshot {
    let events = lifecycle.events();
    observe_config(
        lifecycle,
        settings_status(state.settings.as_ref().map(SettingsSnapshot::origin)),
    );
    let settings = state
        .paths
        .as_ref()
        .map(|root| root.0.clone())
        .or(paths)
        .map(|paths| SettingsClient::new(paths, &events));
    activate_network_settings(&events, &state, None);
    let content = content_client(&events);
    if let Some(paths) = &state.paths {
        content.start_maintenance(paths.0.clone(), maintenance::instances);
    }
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
    let modpacks = modpack_client(&events);
    StartupSnapshot {
        state,
        instances,
        events,
        settings,
        modpacks,
        content,
        relocation: None,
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
    let root = events.root_events(paths.identity());
    events.activate_network_settings(&root, version, || {
        SettingsSnapshot::apply_network_settings(state.settings.as_ref());
    })
}

fn observe_config(lifecycle: &mut DesktopLifecycle, status: StageStatus) {
    lifecycle.observe(Stage::Config, status);
    lifecycle.observe(Stage::Secrets, StageStatus::Deferred);
}

fn settings_status(origin: Option<&SettingsOriginView>) -> StageStatus {
    match origin {
        None => StageStatus::Failed,
        Some(
            SettingsOriginView::Quarantined { .. } | SettingsOriginView::ReadOnlyOtherSchema { .. },
        ) => StageStatus::Partial,
        Some(SettingsOriginView::Created | SettingsOriginView::Stored) => StageStatus::Ready,
    }
}

#[cfg(test)]
#[path = "../../../tests/backend/core/src/bootstrap.rs"]
mod tests;
