// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::data::GameSelection;
use axlauncher_core::desktop::settings::{MinecraftRoot, SettingsSnapshot};
use axlauncher_core::desktop::{
    installation::{InstallEvent, InstallRequest, InstallState, InstallTarget, InstallTerminal},
    settings::DownloadOptions,
};
use axlauncher_ui::{AppContext, AsyncApp, Context, Task, WeakEntity, Window};
use tokio::sync::mpsc;

use super::{super::RootView, ProfileCreation};
use crate::event_subscriptions::{LatestSubscription, subscribe_event, subscribe_latest};
use crate::i18n::tr;
use axlauncher_core::desktop::events::EventView;

impl ProfileCreation {
    pub(in crate::panel) fn configure_roots(
        &mut self,
        settings: Option<&SettingsSnapshot>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.destination.configure(settings, window, cx);
        cx.notify();
    }

    fn set_progress(&mut self, progress: Option<InstallState>, cx: &mut Context<'_, Self>) {
        self.install_progress = progress;
        cx.notify();
    }
}

impl RootView {
    pub(in crate::panel) fn install_new_minecraft(
        &mut self,
        root: MinecraftRoot,
        name: String,
        game: &GameSelection,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((data, target)) = self.paths.as_ref().zip(InstallTarget::for_creation(game))
        else {
            self.activity
                .error(tr(cx, "instances.create.loader.unsupported"));
            cx.notify();
            return;
        };
        let options = DownloadOptions::from_snapshot(self.settings.as_ref());
        let request = match InstallRequest::for_root(data, target, options, &self.events) {
            Ok(request) => request,
            Err(error) => {
                self.activity.error(error.to_string());
                cx.notify();
                return;
            }
        };
        let progress = subscribe_latest::<InstallEvent>(
            &self.events,
            request.scope(),
            "new-instance-progress",
        );
        let (registration, terminal) = subscribe_event::<InstallTerminal>(
            &self.events,
            request.terminal_id(),
            "new-instance-settled",
        );
        self.profile_creation.update(cx, |form, cx| {
            form.set_progress(Some(InstallState::Preparing), cx)
        });
        let input = name.clone();
        let task = cx.background_spawn(run_installation(request, root, input));
        cx.spawn(async move |view, cx| {
            let _registration = registration;
            Self::watch_creation(view, cx, &name, progress, terminal, task).await;
        })
        .detach();
    }
    async fn watch_creation(
        view: WeakEntity<Self>,
        cx: &mut AsyncApp,
        name: &str,
        mut progress: LatestSubscription<EventView<InstallEvent>>,
        mut terminal: mpsc::Receiver<EventView<InstallTerminal>>,
        task: Task<Result<std::path::PathBuf, String>>,
    ) {
        let result = loop {
            tokio::select! {
                event = terminal.recv() => {
                    break if event.is_some() { task.await } else { Err("The installation result could not be observed.".into()) };
                }
                true = progress.changed() => {
                    let state = progress.latest().map(|event| event.payload().state);
                    if view.update(cx, |view, cx| view.set_creation_progress(state, cx)).is_err() {
                        return;
                    }
                }
            }
        };
        if let Err(error) = view.update(cx, |view, cx| {
            view.set_creation_progress(None, cx);
            view.show_creation(name, result, cx);
        }) {
            tracing::debug!(%error, "Installation reply outlived the view");
        }
    }

    fn set_creation_progress(&self, state: Option<InstallState>, cx: &mut Context<'_, Self>) {
        self.profile_creation
            .update(cx, |form, cx| form.set_progress(state, cx));
    }
}

async fn run_installation(
    request: InstallRequest,
    root: MinecraftRoot,
    name: String,
) -> Result<std::path::PathBuf, String> {
    request.install_minecraft(&root, &name, drop)
}
