// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Operation-scoped launch subscriptions and instance launch state.

use std::path::Path;

use axlauncher_core::desktop::{
    installation::InstallTarget,
    launching::{LaunchFailureKind, LaunchOutcome, LaunchState, LaunchTerminal},
};
use axlauncher_ui::{AnyWindowHandle, AppContext, AsyncApp, Context, WeakEntity};

use crate::installations::Installation;
use crate::launches::{self, Launch};

use super::RootView;

impl RootView {
    pub(super) fn stop(&mut self, directory: &Path, cx: &mut Context<'_, Self>) {
        if let Some(control) = self.launch_controls.get(directory) {
            control.stop();
        }
        if let Some((version, _)) = self.launches.get(directory) {
            let version = version.clone();
            self.set_launch(directory, &version, Launch::Stopping, cx);
        }
    }

    /// Follows a started launch until it settles, reporting as the row expects.
    pub(super) async fn watch_launch(
        launch: launches::LaunchTask,
        view: WeakEntity<Self>,
        window: AnyWindowHandle,
        cx: &mut AsyncApp,
    ) {
        let launches::LaunchTask {
            control: _,
            game_root,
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
                    let report = event.payload().has_report().then_some(event.payload().attempt());
                    if let Some(event) = updates.try_latest() {
                        let _ = view.update(cx, |view, cx| {
                            view.set_launch(
                                &directory,
                                &version,
                                launch_status(event.payload()),
                                cx,
                            )
                        });
                    }
                    if view.update(cx, |view, cx| {
                        view.apply_launch_terminal(&game_root, &directory, &version, event, cx)
                    }).is_ok()
                        && let Some(report) = report
                        && let Err(error) = cx.update_window(window, |_, window, cx| {
                            super::crash_dialog::open_report(report, window, cx);
                        })
                    {
                        tracing::debug!(%error, "Launch window closed before the crash report arrived");
                    }
                    return;
                }
            }
        }
    }

    fn apply_launch_terminal(
        &mut self,
        root: &Path,
        directory: &Path,
        version: &str,
        terminal: axlauncher_core::desktop::events::EventView<LaunchTerminal>,
        cx: &mut Context<'_, Self>,
    ) {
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
            LaunchOutcome::Failed(LaunchFailureKind::NeedsInstall) => {
                self.clear_completed_installation(root, directory);
                Launch::NeedsInstall(
                    terminal
                        .payload()
                        .reason()
                        .unwrap_or(crate::i18n::tr(cx, "launch.needs-install"))
                        .to_owned(),
                )
            }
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
        self.set_launch(directory, version, launch, cx);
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

    /// Forgets a completed install for the profile at `directory`, so a launch
    /// that found files missing offers Install again.
    pub(crate) fn clear_completed_installation(&mut self, root: &Path, directory: &Path) {
        let Some(key) = self
            .instances
            .find(directory)
            .and_then(InstallTarget::for_instance)
            .map(|target| target.key())
        else {
            return;
        };
        if let Some(states) = self.installations.get_mut(root)
            && matches!(states.get(&key), Some(Installation::Complete))
        {
            states.remove(&key);
        }
    }
}

fn launch_status(event: &axlauncher_core::desktop::launching::LaunchEvent) -> Launch {
    match event.state {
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
