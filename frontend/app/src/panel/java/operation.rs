// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Java controls and their corresponding desktop service operations.

use axlauncher_core::desktop::instance_model::Instance;
use axlauncher_core::desktop::java;
use axlauncher_ui::Context;

#[cfg(feature = "dev-tools")]
use super::JavaEvent;
use super::JavaPanel;
pub(super) use java::{JavaOperation as Operation, JavaOperationError as OperationError};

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

    #[cfg(feature = "dev-tools")]
    pub(super) fn writes(&self) -> bool {
        matches!(self, Self::Discovering | Self::SavingCatalog)
    }
}

pub(in crate::panel) fn preference_owner(instance: &Instance) -> String {
    instance
        .profile_id()
        .map_or_else(|| format!("{:?}", instance.id()), str::to_owned)
}

fn activity(operation: &Operation) -> Activity {
    match operation {
        Operation::Startup => Activity::Starting,
        Operation::Refresh => Activity::Loading,
        Operation::Discover => Activity::Discovering,
        Operation::Remove(_) => Activity::Removing,
        Operation::Select { profile, .. } => Activity::SavingProfile(profile.clone()),
        Operation::SelectMinecraft { instance, .. } => {
            Activity::SavingProfile(preference_owner(instance))
        }
        _ => Activity::SavingCatalog,
    }
}

impl JavaPanel {
    pub(super) fn run(&mut self, operation: Operation, cx: &mut Context<'_, Self>) {
        let Some(paths) = self.begin(activity(&operation)) else {
            return;
        };
        let root = paths.identity().to_owned();
        #[cfg(feature = "dev-tools")]
        if matches!(operation, Operation::Refresh) {
            cx.emit(JavaEvent::RefreshStarted);
        }
        let reply = java::submit(paths, &self.events, operation);
        cx.spawn(async move |view, cx| {
            let outcome = reply.await;
            view.update(cx, |view, cx| view.finish(&root, outcome, cx))
                .unwrap_or_else(
                    |error| tracing::debug!(%error, "Java catalog reply outlived the view"),
                );
        })
        .detach();
        cx.notify();
    }
}
