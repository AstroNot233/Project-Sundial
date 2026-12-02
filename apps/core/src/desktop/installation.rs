// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop orchestration for vanilla and mod-loader installations.

use std::path::Path;

use axlauncher_event::{EventId, EventScope, Reservation, ReserveError};
use axlauncher_install::prepare::Progress;
use axlauncher_observability::operation_span;
use axlauncher_spi::LoaderKind;
use axlauncher_state::profile::{self, Game};
use axlauncher_storage::DataDir;
use axlauncher_worker::installation as worker;
use uuid::Uuid;

use super::{
    events::DesktopEvents,
    instance_model::{Instance, InstanceId},
    java, on_worker,
    sources::DownloadOptions,
};

mod observe;

pub use axlauncher_worker::Cancellation as InstallCancellation;
use observe::Observation;
pub use observe::{
    InstallEvent, InstallOutcome, InstallPurpose, InstallRetry, InstallState, InstallTerminal,
};

/// What a profile asks to install, independent of the version ID produced by a loader.
pub struct InstallTarget(worker::Target);

impl InstallTarget {
    pub fn for_instance(instance: &Instance) -> Option<Self> {
        Self::for_game(instance.profile()?.game()?)
    }

    /// Shared installations exclude isolated runtimes and unsupported loaders.
    pub fn for_game(game: &Game) -> Option<Self> {
        if game.is_runtime_isolated() {
            return None;
        }
        let game_version = game.minecraft.clone();
        if game.is_vanilla() {
            return Some(Self(worker::Target::new(game_version, None)));
        }
        let loader = game.loader.as_ref()?;
        let kind = LoaderKind::parse(&loader.kind)?;
        if !axlauncher_loader::supported_kinds().any(|supported| supported == kind) {
            return None;
        }
        let version = loader
            .version
            .as_deref()
            .map(str::trim)
            .filter(|version| !version.is_empty())
            .map(str::to_owned);
        Some(Self(worker::Target::new(
            game_version,
            Some((kind, version)),
        )))
    }

    /// A loader slot follows the requested game, loader kind and selected build.
    pub fn key(&self) -> String {
        let minecraft = self.0.game_version();
        let Some((kind, build)) = self.0.loader() else {
            return minecraft.to_owned();
        };
        let key = format!("{minecraft}:{kind}");
        match build {
            Some(version) => format!("{key}:{version}"),
            None => key,
        }
    }

    pub fn is_loader(&self) -> bool {
        self.0.loader().is_some()
    }
}

/// An install slot for the front end, if the profile is installable.
pub fn install_key(game: &Game) -> Option<String> {
    Some(InstallTarget::for_game(game)?.key())
}

/// A desktop install attempt with the current paths and download policy.
pub struct InstallRequest {
    data: DataDir,
    target: InstallTarget,
    options: DownloadOptions,
    events: DesktopEvents,
    terminal: Option<Reservation>,
    cancellation: InstallCancellation,
    scope: EventScope,
    instance: Option<InstanceId>,
    retry: bool,
}

impl InstallRequest {
    pub fn new(
        data: &DataDir,
        target: InstallTarget,
        options: DownloadOptions,
        events: &DesktopEvents,
    ) -> Result<Self, ReserveError> {
        let scope = EventScope::Installation(Uuid::new_v4());
        Ok(Self {
            data: data.clone(),
            target,
            options,
            events: events.clone(),
            terminal: Some(events.try_reserve(EventScope::System)?),
            cancellation: InstallCancellation::default(),
            scope,
            instance: None,
            retry: false,
        })
    }

    pub fn with_retry(mut self, retry: bool) -> Self {
        self.retry = retry;
        self
    }

    pub fn with_cancellation(mut self, cancellation: InstallCancellation) -> Self {
        self.cancellation = cancellation;
        self
    }

    pub fn scope(&self) -> EventScope {
        self.scope
    }

    pub fn terminal_id(&self) -> EventId {
        self.terminal
            .as_ref()
            .expect("install terminal reservation")
            .id()
    }

    pub fn with_instance(mut self, instance: Option<InstanceId>) -> Self {
        self.instance = instance;
        self
    }

    /// Installs shared vanilla files or writes the completed loader version to the profile.
    /// Call off the UI thread.
    pub fn install(self, directory: &Path) -> Result<Option<String>, String> {
        let is_loader = self.target.is_loader();
        self.run(
            InstallPurpose::Profile,
            |_| {},
            |installed| finish_profile(directory, is_loader, installed),
        )
    }

    /// Prepares a shared game version for a staged modpack before it can publish.
    pub fn prepare(self, report: impl FnMut(Progress)) -> Result<String, String> {
        self.run(InstallPurpose::GamePreparation, report, |installed| {
            installed
        })
    }

    fn run<T>(
        mut self,
        purpose: InstallPurpose,
        mut report: impl FnMut(Progress),
        finish: impl FnOnce(Result<String, String>) -> Result<T, String>,
    ) -> Result<T, String> {
        let terminal = self.terminal.take().expect("install terminal reservation");
        let mut observation = Observation::new(
            &self.events,
            self.scope,
            terminal,
            purpose,
            self.instance,
            self.retry,
        );
        let _span = operation_span("install", observation.trace()).entered();
        let command = worker::Command::new(
            &self.data,
            self.target.0,
            self.options.mirrors(),
            self.options.concurrency(),
            java::install_snapshot(&self.data),
        );
        let cancellation = self.cancellation.clone();
        let trace = observation.trace();
        let trace = axlauncher_observability::TraceContext::from_parts(
            trace.trace_id,
            trace.span_id,
            trace.parent_span_id,
        );
        observation.started();
        let installed = on_worker(worker::install_traced(
            Some(trace),
            &self.data,
            command,
            self.options.downloader(&self.data),
            cancellation,
            |path, major| java::register_provisioned(&self.data, &path, major),
            |update| observation.update(update, &mut report),
        ))
        .unwrap_or_else(|error| Err(error.to_string()));
        let resolved = installed.as_ref().ok().cloned();
        let result = finish(installed);
        let outcome = if result.is_ok() {
            InstallOutcome::Ready
        } else if !self.cancellation.is_pending() || observation.was_cancelled() {
            InstallOutcome::Canceled
        } else {
            InstallOutcome::Failed
        };
        let reason = result.as_ref().err().cloned();
        observation.finish(outcome, resolved, reason);
        result
    }
}

fn finish_profile(
    directory: &Path,
    is_loader: bool,
    installed: Result<String, String>,
) -> Result<Option<String>, String> {
    if is_loader {
        return persist_loader_result(directory, installed).map(Some);
    }
    installed.map(|_| None)
}

fn persist_loader_result(
    directory: &Path,
    installed: Result<String, String>,
) -> Result<String, String> {
    let recorded = installed.and_then(|version| {
        profile::mark_installed(directory, &version).map_err(|error| error.to_string())?;
        Ok(version)
    });
    if recorded.is_err() {
        let _ = profile::mark_failed(directory);
    }
    recorded
}

#[cfg(test)]
#[path = "../../../../tests/apps/core/src/desktop/installation.rs"]
mod tests;
