// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop facade and resumable attempt handle for modpack installation.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axlauncher_event::{EventId, EventScope, Reservation, ReserveError};
use axlauncher_modpack::{ModpackPlugin, OptionId, Pack, PlanOptions};
use axlauncher_state::{MinecraftRoot, profile::ProfileFolderName};
use axlauncher_storage::{DataDir, DataPath};
use uuid::Uuid;

use super::install::{install_new, install_pending};
use super::observation::Attempt;
use super::state::{Completed, InstallInputs, PendingInstall, RunContext};
use super::types::{
    Cancellation, ManualFilePrompt, ModpackInspectError, ModpackInspectView, ModpackInstallError,
    ModpackRunError, ModpackTerminalOutcome,
};
use crate::desktop::events::DesktopEvents;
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
            &self.events,
        )?;
        Ok(ModpackInstallHandle::new(
            RunContext {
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
    Suspended(Box<PendingInstall>),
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
    cancellation: Cancellation,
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
        events: &DesktopEvents,
    ) -> Result<Self, ReserveError> {
        let scope = EventScope::Installation(Uuid::new_v4());
        let terminal = events.try_reserve(EventScope::System)?;
        Ok(Self {
            source,
            folder,
            local,
            options,
            scope,
            terminal,
            cancellation: Cancellation::default(),
        })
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

    /// Cancels the current attempt before it commits a profile.
    pub fn cancel(&self) {
        match &*self.lock() {
            HandleState::Active(active) => active.cancellation.cancel(),
            HandleState::Running(cancellation) => cancellation.cancel(),
            HandleState::Suspended(_) | HandleState::Finished => {}
        }
    }

    pub fn is_minecraft(&self) -> bool {
        self.inner.run.minecraft.is_some()
    }

    pub fn is_suspended(&self) -> bool {
        matches!(&*self.lock(), HandleState::Suspended(_))
    }

    /// Files the user must supply before a suspended handle can continue.
    pub fn manual_files(&self) -> Vec<ManualFilePrompt> {
        match &*self.lock() {
            HandleState::Suspended(pending) => pending.pack.manual_files(),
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
        if !matches!(&*state, HandleState::Suspended(_)) {
            return Err(ModpackInstallError::Folder(io::Error::new(
                io::ErrorKind::InvalidInput,
                "This modpack attempt is not waiting for manual files.",
            )));
        }
        let terminal = self.inner.run.events.try_reserve(EventScope::System)?;
        let HandleState::Suspended(pending) = std::mem::replace(&mut *state, HandleState::Finished)
        else {
            return Err(ModpackInstallError::Folder(io::Error::new(
                io::ErrorKind::InvalidInput,
                "This modpack attempt is not waiting for manual files.",
            )));
        };
        *state = HandleState::Active(Box::new(Active {
            source: Source::Pending(pending),
            folder,
            local,
            options,
            scope: EventScope::Installation(Uuid::new_v4()),
            terminal,
            cancellation: Cancellation::default(),
        }));
        Ok(())
    }

    /// Runs the current attempt. Mutating work happens off the UI thread.
    pub fn run(&self) -> Result<(), ModpackRunError> {
        let active = self.take_active()?;
        let (completed, attempt) = self.execute(active);
        let attempt = attempt.into_inner().unwrap_or_else(PoisonError::into_inner);
        let outcome = match completed {
            Completed::Installed { root_data_packs } => {
                *self.lock() = HandleState::Finished;
                ModpackTerminalOutcome::Installed { root_data_packs }
            }
            Completed::NeedsFiles {
                pending,
                files,
                error,
            } => {
                *self.lock() = HandleState::Suspended(pending);
                ModpackTerminalOutcome::NeedsFiles {
                    manual_files: files.len(),
                    error,
                }
            }
            Completed::Failed(reason) => {
                *self.lock() = HandleState::Finished;
                ModpackTerminalOutcome::Failed { reason }
            }
            Completed::Cancelled => {
                *self.lock() = HandleState::Finished;
                ModpackTerminalOutcome::Cancelled
            }
        };
        attempt.finish(outcome);
        Ok(())
    }

    fn take_active(&self) -> Result<Active, ModpackRunError> {
        let mut state = self.lock();
        let running = match &*state {
            HandleState::Active(active) => active.cancellation.clone(),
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

    fn execute(&self, active: Active) -> (Completed, Mutex<Attempt>) {
        let Active {
            source,
            folder,
            local,
            options,
            scope,
            terminal,
            cancellation,
        } = active;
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
        (completed, attempt)
    }
}
