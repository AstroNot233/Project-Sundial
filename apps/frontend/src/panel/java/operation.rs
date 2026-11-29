// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Java controls and their corresponding desktop service operations.

use std::path::PathBuf;

use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_core::desktop::instances::DesktopInstances;
use axlauncher_core::desktop::java::{self, JavaCatalog, JavaRequestSettled};
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::{AppContext, Context};

use super::{JavaEvent, JavaPanel};
use crate::panel::event_updates::subscribe;

pub(super) enum Activity {
    Loading,
    Starting,
    Discovering,
    ChoosingFile,
    SavingCatalog,
    Removing,
    SavingProfile(String),
}

impl Activity {
    pub(super) fn profile(&self) -> Option<&str> {
        match self {
            Self::SavingProfile(profile) => Some(profile),
            _ => None,
        }
    }

    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Loading | Self::Starting => "Loading Java list…",
            Self::Discovering => "Discovering Java installations…",
            Self::ChoosingFile => "Choose a Java executable.",
            Self::SavingCatalog | Self::Removing | Self::SavingProfile(_) => {
                "Saving Java settings…"
            }
        }
    }

    pub(super) fn writes(&self) -> bool {
        matches!(self, Self::Discovering | Self::SavingCatalog)
    }
}

pub(super) enum Operation {
    Startup,
    Refresh,
    Discover,
    Add(PathBuf),
    Remove(PathBuf),
    Prefer {
        major: u32,
        path: PathBuf,
    },
    Select {
        profile: String,
        path: Option<PathBuf>,
    },
}

#[derive(Debug)]
pub(super) enum OperationError {
    LoadOrSave(String),
    RefreshAfterSave(String),
}

impl Operation {
    pub(super) fn activity(&self) -> Activity {
        match self {
            Self::Startup => Activity::Starting,
            Self::Refresh => Activity::Loading,
            Self::Discover => Activity::Discovering,
            Self::Remove(_) => Activity::Removing,
            Self::Select { profile, .. } => Activity::SavingProfile(profile.clone()),
            _ => Activity::SavingCatalog,
        }
    }

    pub(super) fn run(
        self,
        paths: &DataDir,
        events: &DesktopEvents,
    ) -> Result<JavaCatalog, OperationError> {
        let change = match self {
            Self::Startup => return java::startup(paths).map_err(load_error),
            Self::Discover => return java::discover(paths).map_err(load_error),
            Self::Refresh => {
                return java::list(paths).map_err(load_error);
            }
            Self::Add(path) => java::add(paths, &path).map(|_| ()),
            Self::Remove(path) => {
                java::remove(&DesktopInstances::new(paths.clone(), events), &path).map(|_| ())
            }
            Self::Prefer { major, path } => java::set_preferred(paths, major, &path),
            Self::Select { profile, path } => java::set_profile_preference(
                &DesktopInstances::new(paths.clone(), events),
                &profile,
                path.as_deref(),
            ),
        };
        change.map_err(load_error)?;
        java::list(paths).map_err(|error| {
            OperationError::RefreshAfterSave(format!(
                "Java settings were saved. Reload the launcher data to see them. {error}"
            ))
        })
    }
}

impl JavaPanel {
    pub(super) fn run(&mut self, operation: Operation, cx: &mut Context<'_, Self>) {
        let refreshing = matches!(operation, Operation::Refresh);
        let Some(paths) = self.begin(operation.activity()) else {
            return;
        };
        let root = paths.path(DataPath::Root).to_owned();
        let completion = match JavaRequestSettled::reserve(&self.events) {
            Ok(completion) => completion,
            Err(error) => {
                self.finish(
                    &root,
                    Err(OperationError::LoadOrSave(error.to_string())),
                    cx,
                );
                return;
            }
        };
        let (registration, mut settled) = subscribe(
            &self.events,
            completion.scope(),
            "java-request-settled",
            |_: &JavaRequestSettled| true,
        );
        if refreshing {
            cx.emit(JavaEvent::RefreshStarted);
        }
        let events = self.events.clone();
        let task =
            cx.background_spawn(completion.run(async move { operation.run(&paths, &events) }));
        cx.spawn(async move |view, cx| {
            let _registration = registration;
            settled
                .recv()
                .await
                .expect("live Java completion subscription");
            let outcome = task.await;
            let _ = view.update(cx, |view, cx| view.finish(&root, outcome, cx));
        })
        .detach();
        cx.notify();
    }
}

fn load_error(error: java::JavaCatalogError) -> OperationError {
    OperationError::LoadOrSave(error.to_string())
}
