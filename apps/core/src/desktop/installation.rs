// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop orchestration for vanilla and mod-loader installations.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axlauncher_event::{EventId, EventScope, Reservation, ReserveError};
use axlauncher_install::prepare::Progress;
use axlauncher_minecraft_instances::{StagedInstance, check_writable_tree};
use axlauncher_observability::operation_span;
use axlauncher_spi::LoaderKind;
use axlauncher_state::profile::{self, Game};
use axlauncher_state::{MinecraftRoot, load_settings};
use axlauncher_storage::{DataDir, DataPath, GameAccess, GameDir, GameLayout, ManagedFile};
use axlauncher_worker::installation as worker;
use uuid::Uuid;

use super::{
    events::DesktopEvents,
    instance_model::{Instance, InstanceId, InstanceKey},
    instances::{CommitSelection, DesktopInstances, InstanceChange, InstanceCreation},
    java, on_worker,
    sources::DownloadOptions,
};

pub mod catalog;
mod observe;

pub use axlauncher_worker::Cancellation as InstallCancellation;
use observe::Observation;
pub use observe::{
    InstallEvent, InstallOutcome, InstallPurpose, InstallRetry, InstallState, InstallTerminal,
};

/// What a profile asks to install, independent of the version ID produced by a loader.
pub struct InstallTarget(worker::Target, Option<String>);

impl InstallTarget {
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

    /// Shared installations exclude isolated runtimes and unsupported loaders.
    pub fn for_game(game: &Game) -> Option<Self> {
        if game.is_runtime_isolated() {
            return None;
        }
        let game_version = game.minecraft.clone();
        if game.is_vanilla() {
            return Some(Self(worker::Target::new(game_version, None), None));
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
        Some(Self(
            worker::Target::new(game_version, Some((kind, version))),
            None,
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

    /// Prepares a shared game version for a staged modpack before it can publish.
    pub fn prepare(self, report: impl FnMut(Progress)) -> Result<String, String> {
        self.run(
            InstallPurpose::GamePreparation,
            report,
            Ok,
            std::convert::identity,
        )
    }

    /// Installs and publishes a named version in a registered root.
    pub fn install_minecraft(
        self,
        root: &MinecraftRoot,
        name: &str,
        report: impl FnMut(Progress),
    ) -> Result<PathBuf, String> {
        let current =
            load_settings(self.data.path(DataPath::Root)).map_err(|error| error.to_string())?;
        if !current
            .data
            .minecraft_roots()
            .any(|registered| registered == root)
        {
            return Err("This Minecraft root is no longer registered.".into());
        }
        let instances = DesktopInstances::bind(self.data.clone(), &self.events, root.path());
        let commit = instances
            .begin_change(CommitSelection::MayChange)
            .map_err(|error| error.to_string())?;
        let tree = GameDir::new(
            root.path(),
            GameLayout::Minecraft {
                launcher_cache: self.data.path(DataPath::Cache).to_path_buf(),
            },
        );
        let instance = InstanceKey::Minecraft {
            root: root.id(),
            folder: name.to_owned(),
        }
        .id();
        let (stage, lock) =
            StagedInstance::begin(tree.clone(), name).map_err(|error| error.to_string())?;
        let lock = Arc::new(lock);
        let staging = stage.staging().to_path_buf();
        let base = self.target.0.game_version().to_owned();
        let loader_expected = self.target.is_loader();
        let cancellation = self.cancellation.clone();
        self.with_instance(Some(instance)).run(
            InstallPurpose::NewInstance,
            report,
            |command| {
                Ok(command.with_minecraft(
                    worker::MinecraftInstall::staged(&tree, name.to_owned(), staging),
                    Arc::clone(&lock),
                ))
            },
            |installed| {
                installed?;
                if loader_expected
                    && !ManagedFile::MinecraftLoaderInput
                        .path(stage.staging())
                        .is_file()
                {
                    return Err("The loader did not produce a staged version document.".into());
                }
                if !cancellation.begin_commit() {
                    return Err("Installation cancelled.".into());
                }
                let path = stage.publish(&base).map_err(|error| error.to_string())?;
                commit.publish(
                    Some(instance),
                    InstanceChange::Created(InstanceCreation::New),
                );
                Ok(path)
            },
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
) -> Result<(worker::MinecraftInstall, Arc<std::fs::File>), String> {
    if request.target.1.as_deref() != Some(instance.name()) {
        return Err("The repair request does not match this Minecraft instance.".into());
    }
    let location = instance.location();
    let root = location
        .minecraft_root_id()
        .ok_or("A Minecraft instance is required.")?;
    let tree = location.tree();
    let current =
        load_settings(request.data.path(DataPath::Root)).map_err(|error| error.to_string())?;
    if !current
        .data
        .minecraft_roots()
        .any(|entry| entry.id() == root && entry.path() == tree.root())
    {
        return Err("This Minecraft root is no longer registered.".into());
    }
    check_writable_tree(tree).map_err(|error| error.to_string())?;
    let lock = tree
        .lock(GameAccess::Install)
        .map(Arc::new)
        .map_err(|error| error.to_string())?;
    let job = worker::MinecraftInstall::repair(
        tree,
        instance.name().to_owned(),
        location.working_directory().to_path_buf(),
    );
    Ok((job, lock))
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
