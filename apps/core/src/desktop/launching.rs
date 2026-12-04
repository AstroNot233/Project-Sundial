// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop launch orchestration across profiles, authentication and local files.

use std::path::Path;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

use axlauncher_domain::{
    memory::{MaximumHeap, MemoryAllocation},
    normalize_game_language,
};
use axlauncher_event::{EventId, EventScope, ReserveError};
use axlauncher_install::{loader, vanilla};
use axlauncher_launch::{
    FlowError, GameLanguage, HeapPolicy, LaunchCommand, LaunchRequest, ProcessLauncher, SystemJava,
    Target,
    flow::{self, VersionInspection},
    plan::Session,
};
use axlauncher_network_spi::ServiceHost;
use axlauncher_observability::operation_span;
use axlauncher_spi::LoaderKind;
use axlauncher_state::{javas, profile::count_enabled_mods};
use axlauncher_storage::{DataDir, DataPath, GameAccess};

use crate::launch_accounts;

use super::downloads::untracked;
use super::{
    accounts::{self, AccountKey, AccountRequestError, DesktopAccounts},
    content::DirectoryHold,
    events::DesktopEvents,
    instance_model::{Instance, LoaderDescriptor},
    java, on_worker,
    settings::{DownloadOptions, SettingsSnapshot},
};

mod observe;
mod processor_check;

pub use observe::{LaunchEvent, LaunchFailureKind, LaunchOutcome, LaunchState, LaunchTerminal};

pub const DEFAULT_GAME_LANGUAGE: &str = "en_us";

mod catalog;
pub use catalog::{loader_versions, minecraft_versions, supported_loaders};

pub enum Player {
    Offline(Session),
    Saved {
        service: Arc<DesktopAccounts>,
        key: AccountKey,
        fallen_proxy: Option<ServiceHost>,
    },
}

#[derive(Debug)]
pub enum LaunchFailure {
    NeedsInstall(String),
    JavaRequired(u32),
    Failed(String),
    Admission(ReserveError),
    Canceled,
}

/// Prevents a launch that has not started its child process yet.
#[derive(Clone, Default)]
pub struct LaunchCancellation(Arc<AtomicBool>);

impl LaunchCancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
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

fn preferred_game_language(settings: Option<&SettingsSnapshot>) -> String {
    settings
        .and_then(|settings| normalize_game_language(settings.default_game_language()))
        .filter(|language| !language.is_empty())
        .unwrap_or_else(|| DEFAULT_GAME_LANGUAGE.to_owned())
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
        let minecraft_root = location.minecraft_root_id();
        let preference = match minecraft_root {
            None => JavaPreference::Profile(instance.profile()?.id().to_owned()),
            Some(root) => JavaPreference::Minecraft(root),
        };
        let vanilla = instance
            .profile()
            .and_then(|profile| profile.game())
            .is_some_and(|profile| profile.is_vanilla() && version == profile.minecraft);
        Some(Self {
            request: LaunchRequest {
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
        let saved = javas::load(self.data.path(DataPath::Root)).map_err(|error| {
            FlowError::JavaConfiguration {
                source: std::io::Error::other(error),
            }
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
    pub fn begin(self, events: &DesktopEvents) -> Result<LaunchAttempt, ReserveError> {
        let scope = EventScope::Launch(uuid::Uuid::new_v4());
        let (terminal, running) = events.reserve_launch(self.instance_directory())?;
        Ok(LaunchAttempt {
            job: self,
            observation: Some(observe::Observation::new(events, scope, terminal)),
            cancellation: LaunchCancellation::default(),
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
    cancellation: LaunchCancellation,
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

    pub fn with_cancellation(mut self, cancellation: LaunchCancellation) -> Self {
        self.cancellation = cancellation;
        self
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
        if self.cancellation.is_cancelled() {
            self.finish_after_dispatch(observe::LaunchOutcome::Canceled, None)
                .await;
            return Err(LaunchFailure::Canceled);
        }
        let session = match resolve_session(player, options).await {
            Ok(session) => session,
            Err(failure) => return self.fail(failure).await,
        };
        if self.cancellation.is_cancelled() {
            self.finish_after_dispatch(observe::LaunchOutcome::Canceled, None)
                .await;
            return Err(LaunchFailure::Canceled);
        }
        self.start_game(&session).await
    }

    async fn start_game(&mut self, session: &Session) -> Result<(), LaunchFailure> {
        let lock = match self.job.request.game_root.lock(GameAccess::Launch) {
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
        if let Err(failure) = self.job.check_files() {
            return self.fail(failure).await;
        }
        let (java, request) = match self.job.configured_launch() {
            Ok(configured) => configured,
            Err(error) => return self.fail(launch_error(error)).await,
        };
        self.advance(observe::LaunchState::Prepared);
        if self.cancellation.is_cancelled() {
            self.finish_after_dispatch(observe::LaunchOutcome::Canceled, None)
                .await;
            return Err(LaunchFailure::Canceled);
        }
        self.advance(observe::LaunchState::Starting);

        // Keep installers out until the child has opened the prepared files,
        // but do not hold the launch lock for the whole play session.
        let running = self
            .observation
            .as_ref()
            .expect("live launch attempt")
            .running_notice();
        let lock = Mutex::new(Some(lock));
        let started = Arc::new(OnceLock::new());
        let process_started = Arc::clone(&started);
        let launcher = ProcessLauncher::reporting(move || {
            drop(lock.lock().expect("launch guard").take());
            process_started.get_or_init(Instant::now);
            running();
        });
        let result = flow::launch_with_session(&java, &launcher, request, session).await;
        self.job.record_playtime(&started);
        match result {
            Ok(_) => {
                self.finish_after_dispatch(observe::LaunchOutcome::Exited, None)
                    .await;
                Ok(())
            }
            Err(error) => self.fail(launch_error(error)).await,
        }
    }

    fn advance(&mut self, state: observe::LaunchState) {
        if let Some(observation) = self.observation.as_mut() {
            observation.advance(state);
        }
    }

    async fn fail(&mut self, failure: LaunchFailure) -> Result<(), LaunchFailure> {
        let (outcome, reason) = failure_details(&failure);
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

fn heap_policy(
    heap: Option<MaximumHeap>,
    loader: Option<&LoaderDescriptor<'_>>,
    settings: Option<&SettingsSnapshot>,
) -> HeapPolicy {
    let preference = heap.map_or_else(
        || settings.map(SettingsSnapshot::memory).unwrap_or_default(),
        MemoryAllocation::Manual,
    );
    let supports_mods = loader
        .and_then(|loader| LoaderKind::parse(loader.kind()))
        .is_some_and(|kind| kind != LoaderKind::OptiFine);
    match preference {
        MemoryAllocation::Automatic => HeapPolicy::Automatic {
            enabled_mods: supports_mods.then_some(0),
        },
        MemoryAllocation::Manual(heap) => HeapPolicy::Manual(heap),
    }
}

async fn resolve_session(
    player: Player,
    options: DownloadOptions,
) -> Result<Session, LaunchFailure> {
    let (service, key, fallen_proxy) = match player {
        Player::Offline(session) => return Ok(session),
        Player::Saved {
            service,
            key,
            fallen_proxy,
        } => (service, key, fallen_proxy),
    };
    accounts::resolve_for_launch(
        &service,
        saved_session(&service, key, options, fallen_proxy),
    )
    .await
    .map_err(|error| match error {
        AccountRequestError::Admission(error) => LaunchFailure::Admission(error),
        AccountRequestError::Worker(error) => LaunchFailure::Failed(error),
    })
}

async fn saved_session(
    service: &DesktopAccounts,
    key: AccountKey,
    options: DownloadOptions,
    fallen_proxy: Option<ServiceHost>,
) -> Result<Session, String> {
    let identity = service.resolve(key, fallen_proxy.clone()).await?;
    let data = service.data_dir();
    launch_accounts::prepare(identity, key.id(), &data, &untracked(&data, &options))
        .await
        .map(|session| session.with_fallen_proxy(fallen_proxy))
}

fn launch_error(error: FlowError) -> LaunchFailure {
    match error {
        FlowError::NoMatchingJava { required, .. } => LaunchFailure::JavaRequired(required),
        error => LaunchFailure::Failed(error.to_string()),
    }
}

fn failure_details(failure: &LaunchFailure) -> (LaunchOutcome, Option<String>) {
    match failure {
        LaunchFailure::NeedsInstall(reason) => (
            LaunchOutcome::Failed(LaunchFailureKind::NeedsInstall),
            Some(reason.clone()),
        ),
        LaunchFailure::JavaRequired(required) => (
            LaunchOutcome::Failed(LaunchFailureKind::JavaRequired(*required)),
            None,
        ),
        LaunchFailure::Admission(error) => (
            LaunchOutcome::Failed(LaunchFailureKind::Admission),
            Some(error.to_string()),
        ),
        LaunchFailure::Failed(reason) => (
            LaunchOutcome::Failed(LaunchFailureKind::Other),
            Some(reason.clone()),
        ),
        LaunchFailure::Canceled => (LaunchOutcome::Canceled, None),
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/core/src/desktop/launching.rs"]
mod tests;
