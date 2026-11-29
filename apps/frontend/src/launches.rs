// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop task and view state for a Minecraft process.
//!
//! The module starts the launch and hands the view what it observes. Presenting
//! the result belongs to the panel that owns the row.

use crate::i18n::text;

use std::path::PathBuf;

use axlauncher_core::desktop::{
    events::DesktopEvents,
    launching::{LaunchEvent, LaunchFailure, LaunchJob, LaunchTerminal, Player},
    sources::DownloadOptions,
};
use axlauncher_core::event::{EventEnvelope, ReserveError, ScopedRegistration};
use axlauncher_core::state::LauncherLanguage;
use axlauncher_ui::{AppContext, Task};
use tokio::sync::mpsc;

use crate::event_subscriptions::{subscribe, subscribe_event};

#[derive(Clone)]
pub(crate) enum Launch {
    Starting,
    Running,
    Exited,
    Canceled,
    NeedsInstall(String),
    Failed(String),
}

impl Launch {
    pub(crate) fn is_active(&self) -> bool {
        matches!(self, Self::Starting | Self::Running)
    }

    pub(crate) fn message(&self, language: LauncherLanguage) -> &str {
        match self {
            Self::Starting => text(language, "launch.starting"),
            Self::Running => text(language, "launch.running"),
            Self::Exited => text(language, "launch.exited"),
            Self::Canceled => text(language, "launch.cancelled"),
            Self::NeedsInstall(error) | Self::Failed(error) => error,
        }
    }
}

pub(crate) fn start(
    job: LaunchJob,
    player: Player,
    options: DownloadOptions,
    events: &DesktopEvents,
    cx: &mut impl AppContext,
) -> Result<LaunchTask, ReserveError> {
    let attempt = job.begin(events)?;
    let game_root = attempt.game_root().to_path_buf();
    let directory = attempt.instance_directory().to_path_buf();
    let version = attempt.version_id().to_owned();
    let updates =
        subscribe::<LaunchEvent>(events, attempt.scope(), "instance-launch-progress", |_| {
            true
        });
    let terminal =
        subscribe_event::<LaunchTerminal>(events, attempt.terminal_id(), "instance-launch-settled");
    let task = cx.background_spawn(async move { attempt.run(player, options) });
    Ok(LaunchTask {
        game_root,
        directory,
        version,
        updates,
        terminal,
        task,
    })
}

/// A running launch: where it was started, what it reports, and its outcome.
pub(crate) struct LaunchTask {
    pub(crate) game_root: PathBuf,
    pub(crate) directory: PathBuf,
    pub(crate) version: String,
    pub(crate) updates: (
        ScopedRegistration,
        mpsc::Receiver<EventEnvelope<LaunchEvent>>,
    ),
    pub(crate) terminal: (
        ScopedRegistration,
        mpsc::Receiver<EventEnvelope<LaunchTerminal>>,
    ),
    pub(crate) task: Task<Result<(), LaunchFailure>>,
}
