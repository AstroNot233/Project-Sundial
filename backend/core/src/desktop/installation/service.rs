// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop orchestration for vanilla and mod-loader installations.

use std::fs::File;
use std::path::Path;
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

use super::{
    events::DesktopEvents,
    instance_model::{Instance, InstanceId},
    java, on_worker,
    settings::DownloadOptions,
    workspace_relocation::lock_active_workspace,
};

pub use super::downloads::InstallPurpose;
pub(super) use axlauncher_worker::Cancellation as InstallCancellation;

mod minecraft;
mod observe;
mod preparation;
mod stages;
mod upgrade;
mod workspace;

use super::downloads::{DownloadTaskKind, StageKind, TaskOutcome, TaskOwner, TaskStages};
pub(super) use stages::GAME_STAGES;
use stages::InstallStages;

pub use minecraft::StagedMinecraftPack;
use observe::Observation;
pub use observe::{InstallEvent, InstallOutcome, InstallRetry, InstallState, InstallTerminal};
pub(in crate::desktop) use preparation::{Preparation, prepare_shared};
pub use upgrade::{
    DesktopInstanceUpgrade, InstanceUpgradeMode, InstanceUpgradePlan, InstanceUpgradeProgress,
};

/// What a profile asks to install, independent of the version ID produced by a loader.
pub struct InstallTarget(worker::Target, Option<String>);

impl InstallTarget {
    pub fn for_creation(game: &super::data::GameSelection) -> Option<Self> {
        Self::for_game(&game.0)
    }

    pub fn for_profile(instance: &Instance) -> Option<Self> {
        instance.profile()?.map_game(Self::for_game).flatten()
    }

    pub fn for_instance(instance: &Instance) -> Option<Self> {
        if let Some(profile) = instance.profile() {
            return profile.map_game(Self::for_game).flatten();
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

/// A desktop install attempt with the current paths and download policy.
pub struct InstallRequest {
    data: DataDir,
    target: InstallTarget,
    options: DownloadOptions,
    events: DesktopEvents,
    terminal: Option<Reservation>,
    task: Option<TaskStages>,
    scope: EventScope,
    instance: Option<InstanceId>,
    cancellation: InstallCancellation,
}

impl InstallRequest {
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
            task: None,
            scope,
            instance: None,
            cancellation: InstallCancellation::default(),
        })
    }

    pub(in crate::desktop) fn with_cancellation(
        mut self,
        cancellation: InstallCancellation,
    ) -> Self {
        self.cancellation = cancellation;
        self
    }

    fn with_task(mut self, task: TaskStages) -> Self {
        self.task = Some(task);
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
            |installed, stages| {
                let installed =
                    installed.and_then(|version| begin_publish(stages).map(|()| version));
                finish_profile(directory, is_loader, installed)
            },
        )
    }

    /// Prepares a shared game version for a staged modpack before it can publish.
    pub fn prepare(self, report: impl FnMut(Progress)) -> Result<String, String> {
        self.run(
            InstallPurpose::GamePreparation,
            report,
            Ok,
            |installed, _| installed,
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
            |result, stages| result.and_then(|_| finish_repair(stages)),
        )
    }

    fn run<T>(
        mut self,
        purpose: InstallPurpose,
        mut report: impl FnMut(Progress),
        configure: impl FnOnce(worker::Command) -> Result<worker::Command, String>,
        finish: impl FnOnce(Result<String, String>, &TaskStages) -> Result<T, String>,
    ) -> Result<T, String> {
        let terminal = self
            .terminal
            .take()
            .ok_or("No reserved install terminal is available.")?;
        let mut observation = Observation::new(
            &self.events,
            self.scope,
            terminal,
            purpose,
            self.instance,
            false,
        );
        let _span = operation_span("install", observation.trace()).entered();
        let task = self.task.take();
        let (workspace, stages, owner) = match self.admit(task, purpose) {
            Ok(admitted) => admitted,
            Err(error) => {
                observation.finish(InstallOutcome::Failed, None, Some(error.clone()));
                return Err(error);
            }
        };
        observation.started();
        let tracking = InstallStages::new(stages.clone());
        let installed = self.run_worker(
            workspace.as_ref(),
            configure,
            &stages,
            &tracking,
            &mut observation,
            &mut report,
        );
        let installed = if stages.cancellation().is_cancelled() || observation.was_cancelled() {
            Err("Installation cancelled.".into())
        } else {
            installed
        };
        match &installed {
            Ok(_) => tracking.done(),
            Err(_) if !stages.cancellation().is_cancelled() => tracking.fail(),
            Err(_) => (),
        }
        finish_install(purpose, installed, finish, stages, owner, observation)
    }

    fn admit(
        &self,
        task: Option<TaskStages>,
        purpose: InstallPurpose,
    ) -> Result<(Option<File>, TaskStages, Option<TaskOwner>), String> {
        let workspace = lock_active_workspace(&self.data)?;
        let (stages, owner) = match task {
            Some(stages) => (stages, None),
            None => {
                let owner = self.begin_task(purpose)?;
                (owner.stages(), Some(owner))
            }
        };
        Ok((workspace, stages, owner))
    }
    fn begin_task(&self, purpose: InstallPurpose) -> Result<TaskOwner, String> {
        let mut planned = GAME_STAGES.to_vec();
        if matches!(
            purpose,
            InstallPurpose::Profile | InstallPurpose::NewInstance
        ) {
            planned.push(StageKind::Publish);
        }
        self.events
            .download_center()
            .begin_cancellable(
                DownloadTaskKind::Install { purpose },
                &self.target.key(),
                &planned,
                self.cancellation.clone(),
            )
            .map_err(|error| error.to_string())
    }

    fn run_worker(
        &self,
        workspace: Option<&File>,
        configure: impl FnOnce(worker::Command) -> Result<worker::Command, String>,
        stages: &TaskStages,
        tracking: &InstallStages,
        observation: &mut Observation<'_>,
        report: &mut impl FnMut(Progress),
    ) -> Result<String, String> {
        let cancellation = stages.cancellation();
        if cancellation.is_cancelled() {
            return Err("Installation cancelled.".into());
        }
        let command = configure(worker::Command::new(
            &self.data,
            self.target.0.clone(),
            self.options.mirrors(),
            axlauncher_download_spi::DEFAULT_CONCURRENCY,
            java::install_snapshot(&self.data),
        ))?
        .with_workspace_lock(workspace)?;
        on_worker(worker::install_traced(
            Some(observation.trace()),
            &self.data,
            command,
            |_| {
                Ok(stages
                    .stage(tracking.active()?)
                    .downloader(&self.options, &self.data)
                    .into_worker())
            },
            cancellation,
            |path, major| java::register_provisioned(&self.data, &path, major),
            |update| {
                tracking.update(&update);
                observation.update(update, report);
            },
        ))
        .map_err(|error| error.to_string())?
    }
}

fn finish_repair(stages: &TaskStages) -> Result<(), String> {
    if stages.begin_commit() {
        Ok(())
    } else {
        Err("Installation cancelled.".into())
    }
}

fn begin_publish(stages: &TaskStages) -> Result<(), String> {
    if !stages.begin_commit() {
        return Err("Installation cancelled.".into());
    }
    stages.stage(StageKind::Publish).start();
    Ok(())
}

fn finish_install<T>(
    purpose: InstallPurpose,
    installed: Result<String, String>,
    finish: impl FnOnce(Result<String, String>, &TaskStages) -> Result<T, String>,
    stages: TaskStages,
    owner: Option<TaskOwner>,
    observation: Observation<'_>,
) -> Result<T, String> {
    let resolved = match purpose {
        InstallPurpose::NewInstance | InstallPurpose::Repair => None,
        _ => installed.as_ref().ok().cloned(),
    };
    let result = finish(installed, &stages);
    let (outcome, task) = if result.is_ok() {
        (InstallOutcome::Ready, TaskOutcome::Completed)
    } else if stages.cancellation().is_cancelled() || observation.was_cancelled() {
        (InstallOutcome::Canceled, TaskOutcome::Cancelled)
    } else {
        (InstallOutcome::Failed, TaskOutcome::Failed)
    };
    let reason = result.as_ref().err().cloned();
    observation.finish(outcome, resolved, reason);
    if let Some(owner) = owner {
        owner.finish(task);
    }
    result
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
    let current = axlauncher_state::locations::load_locations(&request.data)
        .map_err(|error| error.to_string())?;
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
#[path = "../../../../../tests/backend/core/src/desktop/installation/service.rs"]
mod tests;
