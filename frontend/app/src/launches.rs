// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop task and view state for a Minecraft process.
//!
//! The module starts the launch and hands the view what it observes. Presenting
//! the result belongs to the panel that owns the row.

use crate::i18n::text;

use std::path::PathBuf;

use axlauncher_core::desktop::events::{EventView, ReserveError, ScopedSubscription};
use axlauncher_core::desktop::settings::LauncherLanguage;
use axlauncher_core::desktop::{
    events::DesktopEvents,
    launching::{LaunchEvent, LaunchJob, LaunchTerminal, Player},
    settings::DownloadOptions,
};
use axlauncher_ui::AppContext;
use tokio::sync::mpsc;

use crate::event_subscriptions::{LatestSubscription, subscribe_event, subscribe_latest};

#[derive(Clone)]
pub(crate) enum Launch {
    Starting,
    Running,
    Ready {
        window_shown: bool,
    },
    SlowStart {
        window_shown: bool,
    },
    Stopping,
    Stopped,
    StartupFailed {
        kind: axlauncher_core::desktop::launching::StartupFailure,
        exit: Option<axlauncher_core::desktop::launching::ExitStatusFacts>,
    },
    Crashed {
        kind: axlauncher_core::desktop::launching::CrashKind,
        exit: Option<axlauncher_core::desktop::launching::ExitStatusFacts>,
    },
    Exited,
    Canceled,
    NeedsInstall(String),
    Failed(String),
}

impl Launch {
    pub(crate) fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Starting
                | Self::Running
                | Self::Ready { .. }
                | Self::SlowStart { .. }
                | Self::Stopping
        )
    }

    pub(crate) fn message(&self, language: LauncherLanguage) -> std::borrow::Cow<'_, str> {
        let message = match self {
            Self::Starting => text(language, "launch.starting"),
            Self::Running => text(language, "launch.running"),
            Self::Ready { window_shown } => text(
                language,
                if *window_shown {
                    "launch.ready-window"
                } else {
                    "launch.ready"
                },
            ),
            Self::SlowStart { window_shown } => text(
                language,
                if *window_shown {
                    "launch.slow-start-window"
                } else {
                    "launch.slow-start"
                },
            ),
            Self::Stopping => text(language, "launch.stopping"),
            Self::Stopped => text(language, "launch.stopped"),
            Self::StartupFailed { kind, exit } => {
                return terminal_message(kind_key(*kind), *exit, language).into();
            }
            Self::Crashed { kind, exit } => {
                return terminal_message(crash_key(*kind), *exit, language).into();
            }
            Self::Exited => text(language, "launch.exited"),
            Self::Canceled => text(language, "launch.cancelled"),
            Self::NeedsInstall(error) | Self::Failed(error) => error,
        };
        std::borrow::Cow::Borrowed(message)
    }
}

pub(crate) fn start(
    job: LaunchJob,
    directory: PathBuf,
    player: Player,
    options: DownloadOptions,
    events: &DesktopEvents,
    cx: &mut impl AppContext,
) -> Result<LaunchTask, ReserveError> {
    let attempt = job.begin(events)?;
    let scope = attempt.scope();
    let control = attempt.control();
    let game_root = attempt.game_root().to_path_buf();
    let version = attempt.version_id().to_owned();
    let updates = subscribe_latest::<LaunchEvent>(events, scope, "instance-launch-progress");
    let terminal =
        subscribe_event::<LaunchTerminal>(events, attempt.terminal_id(), "instance-launch-settled");
    let task = cx.background_spawn(async move { attempt.run(player, options) });
    task.detach();
    Ok(LaunchTask {
        control,
        game_root,
        directory,
        version,
        updates,
        terminal,
    })
}

/// A running launch: where it was started, what it reports, and its outcome.
pub(crate) struct LaunchTask {
    pub(crate) control: axlauncher_core::desktop::launching::LaunchControl,
    pub(crate) game_root: PathBuf,
    pub(crate) directory: PathBuf,
    pub(crate) version: String,
    pub(crate) updates: LatestSubscription<EventView<LaunchEvent>>,
    pub(crate) terminal: (
        ScopedSubscription,
        mpsc::Receiver<EventView<LaunchTerminal>>,
    ),
}

pub(crate) fn terminal_message(
    key: &'static str,
    exit: Option<axlauncher_core::desktop::launching::ExitStatusFacts>,
    language: LauncherLanguage,
) -> String {
    let mut message = text(language, key).to_owned();
    if let Some(code) = exit.and_then(|exit| exit.code) {
        let code = if (code as u32) >= 0xc000_0000 && ![-1, -2].contains(&code) {
            format!("0x{:08X}", code as u32)
        } else {
            code.to_string()
        };
        message.push(' ');
        message.push_str(&crate::i18n::interpolate(
            text(language, "launch.exit-code"),
            &[("code", &code)],
        ));
    }
    message
}

fn kind_key(kind: axlauncher_core::desktop::launching::StartupFailure) -> &'static str {
    use axlauncher_core::desktop::launching::StartupFailure::*;
    match kind {
        SpawnFailed => "launch.startup-failed.spawn",
        JvmInit => "launch.startup-failed.jvm-init",
        CrashedDuringInit => "launch.startup-failed.crashed-during-init",
        ExitedBeforeReady => "launch.startup-failed.exited-before-ready",
    }
}
fn crash_key(kind: axlauncher_core::desktop::launching::CrashKind) -> &'static str {
    use axlauncher_core::desktop::launching::CrashKind::*;
    match kind {
        Report => "launch.crashed.report",
        ReportUnsaved => "launch.crashed.report-unsaved",
        Native => "launch.crashed.native",
        AbnormalExit => "launch.crashed.abnormal-exit",
    }
}
