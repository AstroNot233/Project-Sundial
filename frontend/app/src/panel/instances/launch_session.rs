// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Operation-scoped launch subscriptions and instance launch state.

use std::path::Path;

use axlauncher_core::desktop::events::EventView;
use axlauncher_core::desktop::launching::{
    LaunchFailureKind, LaunchOutcome, LaunchState, LaunchTerminal,
};
use axlauncher_ui::{AnyWindowHandle, AppContext, AsyncApp, Context, WeakEntity};

use crate::launches::{self, Launch};

use super::RootView;

impl RootView {
    pub(in crate::panel) fn stop(&mut self, directory: &Path, cx: &mut Context<'_, Self>) {
        if let Some(control) = self.launch_controls.get(directory) {
            control.stop();
        }
        if let Some((version, _)) = self.launches.get(directory) {
            let version = version.clone();
            self.set_launch(directory, &version, Launch::Stopping, cx);
        }
    }

    /// Follows a started launch until it settles, reporting as the row expects.
    pub(in crate::panel) async fn watch_launch(
        launch: launches::LaunchTask,
        view: WeakEntity<Self>,
        window: AnyWindowHandle,
        cx: &mut AsyncApp,
    ) {
        let launches::LaunchTask {
            control: _,
            directory,
            version,
            mut updates,
            terminal: (_terminal_registration, mut terminal),
        } = launch;
        loop {
            tokio::select! {
                changed = updates.changed() => {
                    if !changed {
                        return;
                    }
                    let Some(event) = updates.latest() else {
                        continue;
                    };
                    let launch = launch_status(event.payload());
                    if view
                        .update(cx, |view, cx| {
                            view.set_launch(&directory, &version, launch, cx)
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                event = terminal.recv() => {
                    let Some(event) = event else {
                        return;
                    };
                    let latest = updates.try_latest().map(|event| launch_status(event.payload()));
                    Self::finish_watch(&view, (&directory, &version), event, latest, window, cx);
                    return;
                }
            }
        }
    }

    fn apply_launch_terminal(
        &mut self,
        directory: &Path,
        version: &str,
        terminal: axlauncher_core::desktop::events::EventView<LaunchTerminal>,
        latest: Option<Launch>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(latest) = latest {
            self.set_launch(directory, version, latest, cx);
        }
        self.launch_controls.remove(directory);
        if terminal.payload().has_report() {
            self.crash_reports
                .insert(directory.to_path_buf(), terminal.payload().attempt());
        } else {
            self.crash_reports.remove(directory);
        }
        let launch = match terminal.payload().outcome() {
            LaunchOutcome::Stopped => Launch::Stopped,
            LaunchOutcome::StartupFailed(kind) => Launch::StartupFailed {
                kind,
                exit: terminal.payload().exit(),
            },
            LaunchOutcome::Crashed(kind) => Launch::Crashed {
                kind,
                exit: terminal.payload().exit(),
            },
            LaunchOutcome::Exited => Launch::Exited,
            LaunchOutcome::Canceled => Launch::Canceled,
            LaunchOutcome::Failed(LaunchFailureKind::JavaRequired(required)) => {
                Launch::Failed(crate::i18n::interpolate(
                    crate::i18n::tr(cx, "launch.java-required"),
                    &[("major", &required.to_string())],
                ))
            }
            LaunchOutcome::Failed(_) => Launch::Failed(
                terminal
                    .payload()
                    .reason()
                    .unwrap_or(crate::i18n::tr(cx, "launch.failed"))
                    .to_owned(),
            ),
        };
        if let Launch::Failed(reason) = &launch {
            self.show_operation_error(reason.clone());
        }
        self.set_launch(
            directory,
            terminal.payload().installed_version().unwrap_or(version),
            launch,
            cx,
        );
    }

    pub(crate) fn set_launch(
        &mut self,
        directory: &Path,
        version: &str,
        launch: Launch,
        cx: &mut Context<'_, Self>,
    ) {
        let launch = if self
            .launches
            .get(directory)
            .is_some_and(|(_, previous)| matches!(previous, Launch::Stopping))
            && launch.is_active()
        {
            Launch::Stopping
        } else {
            launch
        };
        #[cfg(feature = "dev-tools")]
        self.activity.record_launch(directory, version, &launch);
        self.launches
            .insert(directory.to_path_buf(), (version.to_owned(), launch));
        self.sync_content_busy(cx);
        cx.notify();
    }
}

impl RootView {
    fn finish_watch(
        view: &WeakEntity<RootView>,
        instance: (&Path, &str),
        event: EventView<LaunchTerminal>,
        latest: Option<Launch>,
        window: AnyWindowHandle,
        cx: &mut AsyncApp,
    ) {
        let (directory, version) = instance;
        let report = event
            .payload()
            .has_report()
            .then_some(event.payload().attempt());
        let applied = view.update(cx, |view, cx| {
            view.apply_launch_terminal(directory, version, event, latest, cx)
        });
        if applied.is_err() {
            return;
        }
        if let Some(report) = report
            && let Err(error) = cx.update_window(window, |_, window, cx| {
                super::crash_dialog::open_report(report, window, cx);
            })
        {
            tracing::debug!(%error, "Launch window closed before the crash report arrived");
        }
    }
}

fn launch_status(event: &axlauncher_core::desktop::launching::LaunchEvent) -> Launch {
    match event.state {
        LaunchState::Installing => Launch::Installing,
        LaunchState::Running if event.slow_start => Launch::SlowStart {
            window_shown: event.window_shown,
        },
        LaunchState::Requested
        | LaunchState::Prepared
        | LaunchState::Starting
        | LaunchState::Running => Launch::Starting,
        LaunchState::Ready => Launch::Ready {
            window_shown: event.window_shown,
        },
    }
}

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/instances/launch_session.rs"]
mod tests;
