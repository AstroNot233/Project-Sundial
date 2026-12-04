// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop facade and resumable attempt handle for modpack installation.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axlauncher_event::{EventId, EventScope, Reservation};
use axlauncher_modpack::{ModpackPlugin, OptionId, Pack, PlanOptions};
use axlauncher_state::{MinecraftRoot, profile::ProfileFolderName};
use axlauncher_storage::{DataDir, DataPath};
use uuid::Uuid;

use super::install::{install_new, install_pending};
use super::observation::Attempt;
use super::state::{Completed, InstallInputs, PendingInstall, RunContext};
use super::types::{
    ManualFilePrompt, ModpackInspectError, ModpackInspectView, ModpackInstallError,
    ModpackRunError, ModpackTerminalOutcome,
};
use crate::desktop::downloads::{
    Cancellation, DownloadTaskKind, NeedsAction, StageKind, TaskId, TaskOutcome, TaskOwner,
};
use crate::desktop::events::DesktopEvents;
use crate::desktop::installation::GAME_STAGES;
use crate::desktop::settings::DownloadOptions;

/// The desktop-facing modpack acquisition service.
#[derive(Clone)]
pub struct DesktopModpacks {
    data: DataDir,
    events: DesktopEvents,
}

impl DesktopModpacks {
    pub fn new(data: DataDir, events: &DesktopEvents) -> Self {
        Self {
            data,
            events: events.clone(),
        }
    }

    /// Reads one archive without touching the data directory.
    pub fn inspect(path: &Path) -> Result<ModpackInspectView, ModpackInspectError> {
        ModpackPlugin::builtin()
            .inspect(path)
            .map(ModpackInspectView::new)
            .map_err(|error| ModpackInspectError(error.to_string()))
    }

    /// Reserves the terminal slot and returns a resumable install handle.
    pub fn begin_install(
        &self,
        pack: &ModpackInspectView,
        (name, minecraft): (&str, Option<MinecraftRoot>),
        selected: &BTreeSet<String>,
        auto_download_restricted: bool,
        options: DownloadOptions,
        local: BTreeMap<String, PathBuf>,
    ) -> Result<ModpackInstallHandle, ModpackInstallError> {
        let folder = ProfileFolderName::new(name)?;
        if minecraft.is_none() {
            folder.check_available(self.data.path(DataPath::Profiles))?;
        }
        let selected = pack.selected_options(selected)?;
        let active = Active::new(
            Source::New {
                pack: pack.shared_pack(),
                selected,
                policy: PlanOptions::default()
                    .with_auto_download_restricted(auto_download_restricted),
            },
            folder,
            local,
            options,
            name,
            &self.events,
        )?;
        let (active, task) = active;
        Ok(ModpackInstallHandle::new(
            RunContext {
                task,
                data: self.data.clone(),
                events: self.events.clone(),
                minecraft: minecraft.map(|root| (root, name.to_owned())),
            },
            HandleState::Active(Box::new(active)),
        ))
    }
}

/// A running or resumable modpack installation.
#[derive(Clone)]
pub struct ModpackInstallHandle {
    inner: Arc<HandleInner>,
}

pub(super) struct HandleInner {
    run: RunContext,
    state: Mutex<HandleState>,
}

enum HandleState {
    Active(Box<Active>),
    Suspended(Box<PendingInstall>, TaskOwner),
    Running(Cancellation),
    Finished,
}

struct Active {
    source: Source,
    folder: ProfileFolderName,
    local: BTreeMap<String, PathBuf>,
    options: DownloadOptions,
    scope: EventScope,
    terminal: Reservation,
    owner: TaskOwner,
}

enum Source {
    New {
        pack: Arc<Pack>,
        selected: BTreeSet<OptionId>,
        policy: PlanOptions,
    },
    Pending(Box<PendingInstall>),
}

impl Active {
    fn new(
        source: Source,
        folder: ProfileFolderName,
        local: BTreeMap<String, PathBuf>,
        options: DownloadOptions,
        name: &str,
        events: &DesktopEvents,
    ) -> Result<(Self, crate::desktop::downloads::TaskStages), ModpackInstallError> {
        let scope = EventScope::Installation(Uuid::new_v4());
        let terminal = events.try_reserve(EventScope::System)?;
        let mut stages = vec![StageKind::ResolvePack, StageKind::PackFiles];
        stages.extend(GAME_STAGES);
        stages.extend([
            StageKind::ManualFiles,
            StageKind::Overrides,
            StageKind::Publish,
        ]);
        let owner = events
            .begin_download(DownloadTaskKind::Modpack, name, &stages)
            .map_err(ModpackInstallError::DownloadsClosed)?;
        let task = owner.stages();
        Ok((
            Self {
                source,
                folder,
                local,
                options,
                scope,
                terminal,
                owner,
            },
            task,
        ))
    }
}

impl ModpackInstallHandle {
    fn new(run: RunContext, state: HandleState) -> Self {
        Self {
            inner: Arc::new(HandleInner {
                run,
                state: Mutex::new(state),
            }),
        }
    }

    /// The progress scope of the current attempt.
    pub fn scope(&self) -> Option<EventScope> {
        let state = self.lock();
        let HandleState::Active(active) = &*state else {
            return None;
        };
        Some(active.scope)
    }

    /// The reserved terminal identity of the current attempt.
    pub fn terminal_id(&self) -> Option<EventId> {
        let state = self.lock();
        let HandleState::Active(active) = &*state else {
            return None;
        };
        Some(active.terminal.id())
    }

    /// Cancels active work or releases a suspended import's staging directory.
    pub fn cancel(&self) {
        let mut state = self.lock();
        match &*state {
            HandleState::Active(active) => active.owner.cancellation().cancel(),
            HandleState::Running(cancellation) => cancellation.cancel(),
            HandleState::Suspended(_, _) => {
                let suspended = std::mem::replace(&mut *state, HandleState::Finished);
                drop(state);
                drop(suspended);
            }
            HandleState::Finished => (),
        }
    }

    pub fn task_id(&self) -> TaskId {
        self.inner.run.task.id()
    }

    pub fn is_minecraft(&self) -> bool {
        self.inner.run.minecraft.is_some()
    }

    pub fn is_suspended(&self) -> bool {
        matches!(&*self.lock(), HandleState::Suspended(_, _))
    }

    /// Files the user must supply before a suspended handle can continue.
    pub fn manual_files(&self) -> Vec<ManualFilePrompt> {
        match &*self.lock() {
            HandleState::Suspended(pending, _) => pending.pack.manual_files(),
            _ => Vec::new(),
        }
    }

    /// Arms a suspended handle with a fresh terminal reservation.
    pub fn resume(
        &self,
        folder: &str,
        options: DownloadOptions,
        local: BTreeMap<String, PathBuf>,
    ) -> Result<(), ModpackInstallError> {
        self.resume_with(folder, options, local, false)
    }

    pub fn skip_manual_and_resume(
        &self,
        folder: &str,
        options: DownloadOptions,
    ) -> Result<(), ModpackInstallError> {
        self.resume_with(folder, options, BTreeMap::new(), true)
    }

    fn resume_with(
        &self,
        folder: &str,
        options: DownloadOptions,
        local: BTreeMap<String, PathBuf>,
        skip: bool,
    ) -> Result<(), ModpackInstallError> {
        if let Some((_, name)) = &self.inner.run.minecraft
            && name != folder
        {
            return Err(ModpackInstallError::Folder(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The staged Minecraft folder cannot be changed.",
            )));
        }
        let folder = ProfileFolderName::new(folder)?;
        let mut state = self.lock();
        if !matches!(&*state, HandleState::Suspended(_, _)) {
            return Err(ModpackInstallError::Folder(io::Error::new(
                io::ErrorKind::InvalidInput,
                "This modpack attempt is not waiting for manual files.",
            )));
        }
        let terminal = self.inner.run.events.try_reserve(EventScope::System)?;
        let HandleState::Suspended(mut pending, owner) =
            std::mem::replace(&mut *state, HandleState::Finished)
        else {
            return Err(ModpackInstallError::Folder(io::Error::new(
                io::ErrorKind::InvalidInput,
                "This modpack attempt is not waiting for manual files.",
            )));
        };
        if skip {
            pending.pack.skip_manual_files();
        }
        owner.resume();
        *state = HandleState::Active(Box::new(Active {
            source: Source::Pending(pending),
            folder,
            local,
            options,
            scope: EventScope::Installation(Uuid::new_v4()),
            terminal,
            owner,
        }));
        Ok(())
    }

    /// Runs the current attempt. Mutating work happens off the UI thread.
    pub fn run(&self) -> Result<(), ModpackRunError> {
        let active = self.take_active()?;
        let (completed, attempt, owner) = self.execute(active);
        let attempt = attempt.into_inner().unwrap_or_else(PoisonError::into_inner);
        attempt.finish(self.finish(completed, owner));
        Ok(())
    }

    fn finish(&self, completed: Completed, owner: TaskOwner) -> ModpackTerminalOutcome {
        let (outcome, task) = match completed {
            Completed::Installed { root_data_packs } => (
                ModpackTerminalOutcome::Installed { root_data_packs },
                TaskOutcome::Completed,
            ),
            Completed::NeedsFiles {
                pending,
                files,
                error,
            } => return self.suspend(pending, files.len(), error, owner),
            Completed::Failed(reason) => (
                ModpackTerminalOutcome::Failed { reason },
                TaskOutcome::Failed,
            ),
            Completed::Cancelled => (ModpackTerminalOutcome::Cancelled, TaskOutcome::Cancelled),
        };
        *self.lock() = HandleState::Finished;
        owner.finish(task);
        outcome
    }

    fn suspend(
        &self,
        pending: Box<PendingInstall>,
        count: usize,
        error: Option<String>,
        owner: TaskOwner,
    ) -> ModpackTerminalOutcome {
        let action = if count > 0 {
            NeedsAction::ManualFiles { count }
        } else {
            NeedsAction::Retry
        };
        let mut state = self.lock();
        if owner.cancellation().is_cancelled() {
            *state = HandleState::Finished;
            drop(state);
            owner.finish(TaskOutcome::Cancelled);
            return ModpackTerminalOutcome::Cancelled;
        }
        owner.needs_action(action);
        *state = HandleState::Suspended(pending, owner);
        ModpackTerminalOutcome::NeedsFiles {
            manual_files: count,
            error,
        }
    }

    fn take_active(&self) -> Result<Active, ModpackRunError> {
        let mut state = self.lock();
        let running = match &*state {
            HandleState::Active(active) => active.owner.cancellation(),
            _ => return Err(ModpackRunError),
        };
        match std::mem::replace(&mut *state, HandleState::Running(running)) {
            HandleState::Active(active) => Ok(*active),
            other => {
                *state = other;
                Err(ModpackRunError)
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, HandleState> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn execute(&self, active: Active) -> (Completed, Mutex<Attempt>, TaskOwner) {
        let Active {
            source,
            folder,
            local,
            options,
            scope,
            terminal,
            owner,
        } = active;
        let cancellation = owner.cancellation();
        let attempt = Mutex::new(Attempt::new(&self.inner.run.events, scope, terminal));
        let completed = match source {
            Source::New {
                pack,
                selected,
                policy,
            } => install_new(
                &self.inner.run,
                pack,
                selected,
                policy,
                InstallInputs {
                    folder,
                    local,
                    options,
                },
                &attempt,
                &cancellation,
            ),
            Source::Pending(pending) => install_pending(
                &self.inner.run,
                pending,
                InstallInputs {
                    folder,
                    local,
                    options,
                },
                &attempt,
                &cancellation,
            ),
        };
        (completed, attempt, owner)
    }
}
