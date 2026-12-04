// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop orchestration for vanilla and mod-loader installations.

use std::path::Path;
use std::time::Instant;

use axlauncher_event::{EventId, EventMetadata, EventScope, Reservation, ReserveError};
use axlauncher_install::prepare::Progress;
use axlauncher_observability::{Metrics, metric, operation_span};
use axlauncher_spi::LoaderKind;
use axlauncher_state::profile::{self, Game};
use axlauncher_storage::DataDir;
use axlauncher_worker::installation as worker;
use uuid::Uuid;

use super::{events::DesktopEvents, java, on_worker, settings::DownloadOptions};

mod observe;

pub use axlauncher_worker::Cancellation as InstallCancellation;
use observe::Observation;
pub use observe::{
    InstallEvent, InstallOutcome, InstallPurpose, InstallRetry, InstallState, InstallTerminal,
};

/// What a profile asks to install, independent of the version ID produced by a loader.
pub struct InstallTarget(worker::Target);

impl InstallTarget {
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
    profile: Option<Uuid>,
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
            profile: None,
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

    pub fn with_profile(mut self, id: Option<&str>) -> Self {
        self.profile = id.and_then(|id| Uuid::try_parse(id).ok());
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
            self.profile,
            self.retry,
        );
        let _span = operation_span("install", observation.trace()).entered();
        observation.started();
        let installed = run_worker(
            &self.data,
            self.target,
            self.options,
            observation.trace(),
            self.cancellation.clone(),
            |update| observation.update(update, &mut report),
        );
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

pub(super) fn prepare_shared(
    data: &DataDir,
    target: InstallTarget,
    options: DownloadOptions,
    cause: &EventMetadata,
    cancellation: InstallCancellation,
    mut report: impl FnMut(Progress),
) -> Result<String, String> {
    let trace = axlauncher_observability::TraceContext::from_parts(
        cause.trace.trace_id,
        cause.trace.span_id,
        cause.trace.parent_span_id,
    );
    let _span = operation_span("install", trace).entered();
    let started = Instant::now();
    let metrics = Metrics::global();
    metrics.counter(metric::INSTALL_STARTED).inc();
    let result = run_worker(
        data,
        target,
        options,
        trace,
        cancellation.clone(),
        |update| {
            if let worker::Update::Progress(progress) = update {
                report(progress);
            }
        },
    );
    let completed = if result.is_ok() {
        metric::INSTALL_READY
    } else if cancellation.is_pending() {
        metric::INSTALL_FAILED
    } else {
        metric::INSTALL_CANCELLED
    };
    metrics.counter(completed).inc();
    metrics
        .histogram(metric::INSTALL_DURATION)
        .observe(started.elapsed());
    result
}

fn run_worker(
    data: &DataDir,
    target: InstallTarget,
    options: DownloadOptions,
    trace: axlauncher_observability::TraceContext,
    cancellation: InstallCancellation,
    report: impl FnMut(worker::Update),
) -> Result<String, String> {
    if !cancellation.is_pending() {
        return Err("Installation cancelled.".into());
    }
    let command = worker::Command::new(
        data,
        target.0,
        options.mirrors(),
        options.concurrency(),
        java::install_snapshot(data),
    );
    on_worker(worker::install_traced(
        Some(trace),
        data,
        command,
        options.downloader(data),
        cancellation,
        |path, major| java::register_provisioned(data, &path, major),
        report,
    ))
    .map_err(|error| error.to_string())?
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
