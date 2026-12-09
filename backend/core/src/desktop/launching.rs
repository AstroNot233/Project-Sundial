// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop launch orchestration across profiles, authentication and local files.

use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use axlauncher_event::{EventId, EventScope, ReserveError};
use axlauncher_install::{loader, vanilla};
use axlauncher_launch::{
    FlowError, GameLanguage, HeapPolicy, LaunchCommand, LaunchRequest, SystemJava, Target,
    flow::{self, VersionInspection},
    plan::Session,
};
use axlauncher_observability::operation_span;
use axlauncher_state::{javas, profile::count_enabled_mods};
use axlauncher_storage::{DataDir, GameAccess};

use super::{
    content::DirectoryHold,
    events::DesktopEvents,
    instance_model::Instance,
    java, on_worker,
    settings::{DownloadOptions, SettingsSnapshot},
};

pub mod diagnostics;
pub mod log_share;
mod observe;
mod player;
mod preflight;
mod process;
mod processor_check;
use player::resolve_session;
use preflight::{heap_policy, preferred_game_language};

pub use axlauncher_spi::{CrashKind, ExitStatusFacts, GameTermination, StartupFailure};
pub use observe::{LaunchEvent, LaunchFailureKind, LaunchOutcome, LaunchState, LaunchTerminal};
pub use player::Player;
#[cfg(feature = "dev-tools")]
pub use preflight::{LaunchPreflight, LaunchQueryError, preflight};

pub const DEFAULT_GAME_LANGUAGE: &str = "en_us";

mod catalog;
pub use catalog::{
    CatalogQueryError, LoaderBuild, LoaderKind, MinecraftCatalog, MinecraftVersionKind,
    loader_versions, minecraft_versions, supported_loaders,
};

#[derive(Debug)]
pub enum LaunchFailure {
    NeedsInstall(String),
    JavaRequired(u32),
    Failed(String),
    StartupFailed(StartupFailure),
    Crashed(CrashKind),
    Admission(ReserveError),
    Canceled,
}

/// Controls cancellation before spawn and user-requested stop during a game.
#[derive(Clone, Default)]
pub struct LaunchControl {
    stop: axlauncher_spi::StopSignal,
}
impl LaunchControl {
    pub fn stop(&self) {
        self.stop.request();
    }
    pub fn is_requested(&self) -> bool {
        self.stop.is_requested()
    }
}

/// The same profile and version selection for preview, inspection and launch.
pub struct LaunchJob {
    request: LaunchRequest,
    preference: JavaPreference,
    data: DataDir,
    vanilla: bool,
    processors: Option<processor_check::ProcessorCheck>,
}

enum JavaPreference {
    Profile(String),
    Minecraft(uuid::Uuid),
}

impl LaunchJob {
    pub fn for_instance(
        data: &DataDir,
        instance: &Instance,
        player_name: String,
        settings: Option<&SettingsSnapshot>,
    ) -> Option<Self> {
        let game = instance.game()?;
        let version = game.version()?;
        let language = preferred_game_language(settings);
        let location = instance.location();
        let minecraft_root = location
            .registered_root()
            .map(axlauncher_state::MinecraftRoot::id);
        let preference = match minecraft_root {
            None => JavaPreference::Profile(instance.profile()?.id().to_owned()),
            Some(root) => JavaPreference::Minecraft(root),
        };
        let vanilla = instance
            .profile()
            .and_then(|profile| {
                profile.map_game(|game| game.is_vanilla() && version == game.minecraft)
            })
            .unwrap_or_default();
        Some(Self {
            request: LaunchRequest {
                game_marker: None,
                game_root: location.tree().clone(),
                instance_directory: location.working_directory().to_path_buf(),
                version_id: version.to_owned(),
                java_preference: None,
                player_name,
                game_language: Some(GameLanguage::new(game.base().unwrap_or(version), &language)),
                heap: Some(heap_policy(game.memory(), game.loader(), settings)),
            },
            preference,
            data: data.clone(),
            vanilla,
            processors: minecraft_root.and_then(|_| processor_check::ProcessorCheck::new(&game)),
        })
    }

    pub fn game_root(&self) -> &Path {
        self.request.game_root.root()
    }
    pub fn instance_directory(&self) -> &Path {
        &self.request.instance_directory
    }

    pub fn version_id(&self) -> &str {
        &self.request.version_id
    }

    fn lock_version(&self) -> Result<Option<[std::fs::File; 2]>, LaunchFailure> {
        if !matches!(self.preference, JavaPreference::Minecraft(_)) {
            return Ok(None);
        }
        axlauncher_minecraft_instances::check_writable_tree(&self.request.game_root)
            .map_err(|error| LaunchFailure::Failed(error.to_string()))?;
        let game = &self.request.game_root;
        let lock = |access| game.lock(access).map_err(version_lock_error);
        Ok(Some([
            lock(GameAccess::PlayVersion(self.version_id()))?,
            lock(GameAccess::PlayContent(self.instance_directory()))?,
        ]))
    }

    fn record_playtime(&self, started: &OnceLock<Instant>) {
        if matches!(self.preference, JavaPreference::Minecraft(_))
            && let Some(started) = started.get()
            && let Err(error) = axlauncher_minecraft_instances::record_playtime(
                &self.request.game_root,
                self.version_id(),
                started.elapsed(),
            )
        {
            tracing::warn!(%error, "could not record Minecraft playtime");
        }
    }

    pub fn inspect(&self) -> Result<VersionInspection, FlowError> {
        let (java, request) = self.configured_java()?;
        flow::inspect_version(&java, &request)
    }

    pub fn preview(&self, session: &Session) -> Result<LaunchCommand, FlowError> {
        let (java, request) = self.configured_launch()?;
        flow::preview_with_session(&java, &request, session)
    }

    fn configured_launch(&self) -> Result<(SystemJava, LaunchRequest), FlowError> {
        let (java, mut request) = self.configured_java()?;
        if let Some(HeapPolicy::Automatic {
            enabled_mods: Some(count),
        }) = &mut request.heap
        {
            *count = count_enabled_mods(&request.instance_directory).unwrap_or_default();
        }
        Ok((java, request))
    }

    fn configured_java(&self) -> Result<(SystemJava, LaunchRequest), FlowError> {
        let saved = javas::load(&self.data).map_err(|error| FlowError::JavaConfiguration {
            source: std::io::Error::other(error),
        })?;
        let mut request = self.request.clone();
        let path = match &self.preference {
            JavaPreference::Profile(id) => saved.profile_preference(id),
            JavaPreference::Minecraft(root) => saved.minecraft_preference(*root, self.version_id()),
        };
        request.java_preference = path
            .filter(|path| saved.contains(path))
            .map(Path::to_path_buf);
        Ok((java::provider(&self.data, &saved), request))
    }

    /// Reserves the attempt identity before the view subscribes to its events.
    pub fn begin(mut self, events: &DesktopEvents) -> Result<LaunchAttempt, ReserveError> {
        let attempt = uuid::Uuid::new_v4();
        self.request.game_marker = Some(axlauncher_storage::GameMarker::new(&self.data, attempt));
        let scope = EventScope::Launch(attempt);
        let (terminal, running) = events.reserve_launch(self.instance_directory())?;
        Ok(LaunchAttempt {
            job: self,
            observation: Some(observe::Observation::new(events, scope, terminal)),
            control: LaunchControl::default(),
            _running: running,
        })
    }

    fn check_files(&self) -> Result<(), LaunchFailure> {
        let game = &self.request.game_root;
        let version = self.version_id();
        let target = Target::host();
        let checked = if self.vanilla {
            vanilla::check_files(game, version, &target)
        } else {
            loader::check_instance_files(game, self.instance_directory(), version, &target)
        };
        checked
            .and_then(|()| match &self.processors {
                Some(processors) => processors.verify(game, version),
                None => Ok(()),
            })
            .map_err(|error| {
                LaunchFailure::NeedsInstall(format!("Install game files to continue. {error}"))
            })
    }
}

fn version_lock_error(error: axlauncher_storage::LockError) -> LaunchFailure {
    LaunchFailure::Failed(format!("Cannot reserve this Minecraft version: {error}"))
}

/// A reserved launch whose scope and terminal identity are known before it starts.
pub struct LaunchAttempt {
    job: LaunchJob,
    observation: Option<observe::Observation>,
    control: LaunchControl,
    _running: DirectoryHold,
}

impl LaunchAttempt {
    pub fn scope(&self) -> EventScope {
        self.observation
            .as_ref()
            .expect("live launch attempt")
            .scope()
    }

    pub fn terminal_id(&self) -> EventId {
        self.observation
            .as_ref()
            .expect("live launch attempt")
            .terminal_id()
    }

    pub fn control(&self) -> LaunchControl {
        self.control.clone()
    }

    pub fn game_root(&self) -> &Path {
        self.job.game_root()
    }

    pub fn instance_directory(&self) -> &Path {
        self.job.instance_directory()
    }

    pub fn version_id(&self) -> &str {
        self.job.version_id()
    }

    pub fn run(self, player: Player, options: DownloadOptions) -> Result<(), LaunchFailure> {
        let trace = self
            .observation
            .as_ref()
            .expect("live launch attempt")
            .trace();
        let span = operation_span("launch", trace);
        on_worker(tracing::Instrument::instrument(
            self.execute(player, options),
            span,
        ))
        .map_err(|error| LaunchFailure::Failed(error.to_string()))?
    }

    async fn execute(
        mut self,
        player: Player,
        options: DownloadOptions,
    ) -> Result<(), LaunchFailure> {
        if self.control.is_requested() {
            self.finish_after_dispatch(observe::LaunchOutcome::Canceled, None)
                .await;
            return Err(LaunchFailure::Canceled);
        }
        let session = match resolve_session(player, options).await {
            Ok(session) => session,
            Err(failure) => return self.fail(failure).await,
        };
        if self.control.is_requested() {
            self.finish_after_dispatch(observe::LaunchOutcome::Canceled, None)
                .await;
            return Err(LaunchFailure::Canceled);
        }
        let workspace = match super::workspace_relocation::lock_active_workspace(&self.job.data) {
            Ok(guard) => guard,
            Err(error) => return self.fail(LaunchFailure::Failed(error)).await,
        };
        self.start_game(&session, workspace).await
    }

    async fn start_game(
        &mut self,
        session: &Session,
        workspace: Option<std::fs::File>,
    ) -> Result<(), LaunchFailure> {
        let game = match self.job.request.game_root.lock(GameAccess::Launch) {
            Ok(lock) => lock,
            Err(error) => {
                return self
                    .fail(LaunchFailure::Failed(format!(
                        "Cannot lock shared game files for launch: {error}"
                    )))
                    .await;
            }
        };
        let _version = match self.job.lock_version() {
            Ok(version) => version,
            Err(failure) => return self.fail(failure).await,
        };
        let configured = self
            .job
            .check_files()
            .and_then(|()| self.job.configured_launch().map_err(launch_error));
        let (java, request) = match configured {
            Ok(configured) => configured,
            Err(failure) => return self.fail(failure).await,
        };
        self.advance(LaunchState::Prepared);
        if self.control.is_requested() {
            return self.fail(LaunchFailure::Canceled).await;
        }
        self.advance(LaunchState::Starting);
        let running = self
            .observation
            .as_ref()
            .expect("live launch attempt")
            .game_notice();
        let _workspace = workspace;
        let (observer, started) = process::observer(game, running);
        let result = flow::launch_observed(
            &java,
            &axlauncher_launch::ProcessLauncher,
            request,
            session,
            observer,
            self.control.stop.clone(),
        )
        .await;
        self.job.record_playtime(&started);
        match result {
            Ok(outcome) => self.complete_run(outcome, session).await,
            Err(error) => self.fail(launch_error(error)).await,
        }
    }

    async fn complete_run(
        &mut self,
        outcome: axlauncher_launch::LaunchOutcome,
        session: &Session,
    ) -> Result<(), LaunchFailure> {
        let axlauncher_launch::LaunchOutcome { run, command, .. } = outcome;
        if let Some(observation) = self.observation.as_mut() {
            let has_report = diagnostics::record(
                observation.scope(),
                self.job.version_id(),
                &self.job.request.game_root,
                &command,
                &run,
                session,
            )
            .inspect_err(|error| tracing::error!(%error, "game diagnosis could not be prepared"))
            .unwrap_or(false);
            observation.record_run(run.exit, has_report);
        }
        let outcome = match run.termination {
            axlauncher_spi::GameTermination::Exited => LaunchOutcome::Exited,
            axlauncher_spi::GameTermination::Stopped => LaunchOutcome::Stopped,
            axlauncher_spi::GameTermination::StartupFailed(kind) => {
                return self.fail(LaunchFailure::StartupFailed(kind)).await;
            }
            axlauncher_spi::GameTermination::Crashed(kind) => {
                return self.fail(LaunchFailure::Crashed(kind)).await;
            }
        };
        self.finish_after_dispatch(outcome, None).await;
        Ok(())
    }

    fn advance(&mut self, state: observe::LaunchState) {
        if let Some(observation) = self.observation.as_mut() {
            observation.advance(state);
        }
    }

    async fn fail(&mut self, failure: LaunchFailure) -> Result<(), LaunchFailure> {
        let (outcome, reason) = observe::failure_details(&failure);
        self.finish_after_dispatch(outcome, reason).await;
        Err(failure)
    }

    async fn finish_after_dispatch(
        &mut self,
        outcome: observe::LaunchOutcome,
        reason: Option<String>,
    ) {
        if let Some(observation) = self.observation.take() {
            observation.finish_after_dispatch(outcome, reason).await;
        }
    }
}

fn launch_error(error: FlowError) -> LaunchFailure {
    match error {
        FlowError::NoMatchingJava { required, .. } => LaunchFailure::JavaRequired(required),
        FlowError::Launch {
            source: axlauncher_spi::LaunchError::NotFound(_),
            ..
        } => LaunchFailure::StartupFailed(StartupFailure::SpawnFailed),
        error => LaunchFailure::Failed(error.to_string()),
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/desktop/launching.rs"]
mod tests;
