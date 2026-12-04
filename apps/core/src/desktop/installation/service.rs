// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop orchestration for vanilla and mod-loader installations.

use std::fs::File;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use axlauncher_event::{EventId, EventScope, Reservation, ReserveError};
pub use axlauncher_install::prepare::Progress;
use axlauncher_minecraft_instances::check_writable_tree;
use axlauncher_observability::operation_span;
use axlauncher_spi::LoaderKind;
use axlauncher_state::profile::{self, Game};
use axlauncher_storage::{DataDir, DataPath, GameAccess};
use axlauncher_worker::installation as worker;
use uuid::Uuid;

use super::instances::{CommitSelection, InstanceChange, InstanceCreation};
use super::{
    events::DesktopEvents,
    instance_model::{Instance, InstanceId},
    java, on_worker,
    settings::{DownloadOptions, SettingsClient},
};

mod minecraft;
mod observe;
mod preparation;

pub use axlauncher_worker::Cancellation as InstallCancellation;
pub use minecraft::{MinecraftPackSource, StagedMinecraftPack};
use observe::Observation;
pub use observe::{
    InstallEvent, InstallOutcome, InstallPurpose, InstallRetry, InstallState, InstallTerminal,
};
pub(in crate::desktop) use preparation::prepare_shared;

/// What a profile asks to install, independent of the version ID produced by a loader.
pub struct InstallTarget(worker::Target, Option<String>);

impl InstallTarget {
    pub fn for_creation(game: &super::data::GameSelection) -> Option<Self> {
        Self::for_game(&game.0)
    }

    pub fn for_profile(instance: &Instance) -> Option<Self> {
        Self::for_game(instance.profile()?.game()?)
    }

    pub fn profile_version_recorded(instance: &Instance) -> bool {
        instance
            .profile()
            .and_then(|profile| profile.game())
            .is_some_and(|game| game.version_id.is_some())
    }

    pub fn for_instance(instance: &Instance) -> Option<Self> {
        if let Some(profile) = instance.profile() {
            return Self::for_game(profile.game()?);
        }
        let game = instance.game()?;
        let base = game.base().or_else(|| game.version())?;
        let loader = game.loader().and_then(|loader| {
            let kind = LoaderKind::parse(loader.kind())?;
            let build = loader.build()?.to_owned();
            (game.base().is_some() && matches!(kind, LoaderKind::Forge | LoaderKind::NeoForge))
                .then_some((kind, Some(build)))
        });
        Some(Self(
            worker::Target::new(base.to_owned(), loader),
            Some(instance.name().to_owned()),
        ))
    }

    /// A loader slot follows the requested game, loader kind and selected build.
    pub fn key(&self) -> String {
        if let Some(folder) = &self.1 {
            return format!("minecraft-instance:{folder}");
        }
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
    pub fn install_minecraft(
        self,
        root: &axlauncher_state::MinecraftRoot,
        name: &str,
        report: impl FnMut(Progress),
    ) -> Result<PathBuf, String> {
        let staged = match minecraft::NativeStage::new(&self.data, root, name) {
            Ok(staged) => staged,
            Err(error) => return self.reject_new_instance(error),
        };
        self.install_stage(staged, report)
    }

    fn reject_new_instance(mut self, error: String) -> Result<PathBuf, String> {
        let terminal = self.terminal.take().expect("install terminal reservation");
        Observation::new(
            &self.events,
            self.scope,
            terminal,
            InstallPurpose::NewInstance,
            self.instance,
            self.retry,
        )
        .finish(InstallOutcome::Failed, None, Some(error.clone()));
        Err(error)
    }

    fn install_stage(
        self,
        staged: minecraft::NativeStage,
        report: impl FnMut(Progress),
    ) -> Result<PathBuf, String> {
        let instances = staged.instances(&self.data, &self.events);
        let commit = match instances.begin_change(CommitSelection::MayChange) {
            Ok(commit) => commit,
            Err(error) => return self.reject_new_instance(error.to_string()),
        };
        let lock = match staged.lock(&self.data) {
            Ok(lock) => lock,
            Err(error) => return self.reject_new_instance(error),
        };
        let instance = staged.instance();
        let target = staged.worker_target();
        let base = self.target.0.game_version().to_owned();
        let loader_expected = self.target.is_loader();
        let cancellation = self.cancellation.clone();
        let begin_commit = move || cancellation.begin_commit();
        let data = self.data.clone();
        self.with_instance(Some(instance)).run(
            InstallPurpose::NewInstance,
            report,
            |command| Ok(command.with_minecraft(target, Arc::clone(&lock))),
            |installed| {
                installed?;
                let path = staged.publish(&data, &base, loader_expected, begin_commit)?;
                commit.publish(
                    Some(instance),
                    InstanceChange::Created(InstanceCreation::New),
                );
                Ok(path)
            },
        )
    }

    pub fn for_root(
        data: &crate::desktop::data::DataRoot,
        target: InstallTarget,
        options: DownloadOptions,
        events: &DesktopEvents,
    ) -> Result<Self, ReserveError> {
        Self::new(&data.0, target, options, events)
    }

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
            Ok,
            |installed| finish_profile(directory, is_loader, installed),
        )
    }

    /// Restores files in the instance's registered root from its installed version.
    pub fn repair_minecraft(
        self,
        instance: &Instance,
        report: impl FnMut(Progress),
    ) -> Result<(), String> {
        let setup = repair_command(&self, instance);
        self.with_instance(Some(instance.id())).run(
            InstallPurpose::Repair,
            report,
            |command| setup.map(|(job, lock)| command.with_minecraft(job, lock)),
            |result| result.map(|_| ()),
        )
    }

    fn run<T>(
        mut self,
        purpose: InstallPurpose,
        mut report: impl FnMut(Progress),
        configure: impl FnOnce(worker::Command) -> Result<worker::Command, String>,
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
        let command = configure(worker::Command::new(
            &self.data,
            self.target.0,
            self.options.mirrors(),
            self.options.concurrency(),
            java::install_snapshot(&self.data),
        ));
        let cancellation = self.cancellation.clone();
        let trace = observation.trace();
        let trace = axlauncher_observability::TraceContext::from_parts(
            trace.trace_id,
            trace.span_id,
            trace.parent_span_id,
        );
        observation.started();
        let installed = command.and_then(|command| {
            on_worker(worker::install_traced(
                Some(trace),
                &self.data,
                command,
                self.options.downloader(&self.data),
                cancellation,
                |path, major| java::register_provisioned(&self.data, &path, major),
                |update| observation.update(update, &mut report),
            ))
            .unwrap_or_else(|error| Err(error.to_string()))
        });
        let resolved = match purpose {
            InstallPurpose::NewInstance | InstallPurpose::Repair => None,
            _ => installed.as_ref().ok().cloned(),
        };
        let result = finish(installed);
        let outcome = if result.is_ok() {
            InstallOutcome::Ready
        } else if (!self.cancellation.is_pending() && !self.cancellation.is_saving())
            || observation.was_cancelled()
        {
            InstallOutcome::Canceled
        } else {
            InstallOutcome::Failed
        };
        let reason = result.as_ref().err().cloned();
        observation.finish(outcome, resolved, reason);
        result
    }
}

fn repair_command(
    request: &InstallRequest,
    instance: &Instance,
) -> Result<(worker::MinecraftInstall, Arc<[File]>), String> {
    if request.target.1.as_deref() != Some(instance.name()) {
        return Err("The repair request does not match this Minecraft instance.".into());
    }
    let location = instance.location();
    let root = location
        .registered_root()
        .ok_or("A Minecraft instance is required.")?;
    let tree = location.tree();
    let current = SettingsClient::load(&request.data).map_err(|error| error.to_string())?;
    if !current.minecraft_roots().any(|entry| entry == root) {
        return Err("This Minecraft root is no longer registered.".into());
    }
    check_writable_tree(tree).map_err(|error| error.to_string())?;
    let folder = instance.name();
    let directory = location.working_directory();
    let lock = |access| {
        tree.lock(access)
            .map_err(|error| format!("Cannot reserve this Minecraft instance for repair: {error}"))
    };
    let locks = Arc::new([
        lock(GameAccess::Install)?,
        lock(GameAccess::EditVersion(folder))?,
        lock(GameAccess::EditContent(directory))?,
    ]);
    let job = worker::MinecraftInstall::repair(tree, folder.to_owned(), directory.to_path_buf());
    Ok((job, locks))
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
#[path = "../../../../../tests/apps/core/src/desktop/installation/service.rs"]
mod tests;
