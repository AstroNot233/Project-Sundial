// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::RootView;
use crate::i18n::tr;
use axlauncher_core::desktop::launching::{CrashKind, GameTermination, StartupFailure};
use axlauncher_core::desktop::{DesktopRuntime, diagnostics, events::EventScope};
use axlauncher_ui::{App, Button, ElementId, Global, Window, compact_secondary_button};
use std::path::Path;

mod share;
mod view;

/// The shared desktop runtime that drives log share requests from dialogs.
pub(crate) struct LogShareRuntime(pub(crate) DesktopRuntime);

impl Global for LogShareRuntime {}

fn log_share_runtime(cx: &App) -> DesktopRuntime {
    cx.global::<LogShareRuntime>().0.clone()
}

impl RootView {
    pub(super) fn has_crash_report(&self, directory: &Path) -> bool {
        self.crash_reports
            .get(directory)
            .is_some_and(|scope| diagnostics::report(*scope).is_some())
    }

    pub(in crate::panel) fn show_crash_report(
        &self,
        directory: &Path,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(scope) = self.crash_reports.get(directory).copied() else {
            return;
        };
        open_report(scope, window, cx);
    }
}

pub(super) fn open_report(scope: EventScope, window: &mut Window, cx: &mut App) {
    if let Some(report) = diagnostics::report(scope) {
        view::open(report, window, cx);
    }
}

pub(super) fn details_button(
    directory: &Path,
    action: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Button {
    compact_secondary_button(
        ElementId::Name(format!("launch-details:{}", directory.display()).into()),
        false,
        cx,
    )
    .label(tr(cx, "launch.details"))
    .on_click(move |_, window, cx| action(window, cx))
}

fn terminal_title_key(termination: GameTermination) -> &'static str {
    match termination {
        GameTermination::StartupFailed(StartupFailure::SpawnFailed) => "crash.startup.spawn",
        GameTermination::StartupFailed(StartupFailure::JvmInit) => "crash.startup.jvm-init",
        GameTermination::StartupFailed(StartupFailure::CrashedDuringInit) => {
            "crash.startup.crashed-during-init"
        }
        GameTermination::StartupFailed(StartupFailure::ExitedBeforeReady) => {
            "crash.startup.exited-before-ready"
        }
        GameTermination::Crashed(CrashKind::Report) => "crash.runtime.report",
        GameTermination::Crashed(CrashKind::ReportUnsaved) => "crash.runtime.report-unsaved",
        GameTermination::Crashed(CrashKind::Native) => "crash.runtime.native",
        GameTermination::Crashed(CrashKind::AbnormalExit) => "crash.runtime.abnormal-exit",
        GameTermination::Exited | GameTermination::Stopped => "crash.runtime.abnormal-exit",
    }
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/instances/crash_dialog.rs"]
mod tests;
