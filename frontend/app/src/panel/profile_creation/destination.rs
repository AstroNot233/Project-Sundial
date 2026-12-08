// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::data::GameSelection;
use axlauncher_core::desktop::events::EventView;
use axlauncher_core::desktop::installation::{
    InstallEvent, InstallRequest, InstallState, InstallTarget, InstallTerminal,
};
use axlauncher_core::desktop::settings::{
    MinecraftRoot, SettingsCommandError, SettingsCommitted, SettingsRequest, SettingsSnapshot,
};
use axlauncher_ui::{
    AppContext, AsyncApp, AsyncWindowContext, Context, Entity, Task, WeakEntity, Window,
};
use tokio::sync::mpsc;

use super::{super::RootView, BrowseCreationDirectory, ProfileCreation};
use crate::event_subscriptions::{LatestSubscription, subscribe_event, subscribe_latest};
use crate::i18n::tr;
use crate::{file_picker::choose_directory, ui_scheduler::submit_window_reply};

impl ProfileCreation {
    pub(in crate::panel) fn set_directory_editing(
        &mut self,
        editing: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.directory_editing = editing;
        cx.notify();
    }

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
    pub(in crate::panel) fn browse_creation_directory(
        &mut self,
        _: &Entity<ProfileCreation>,
        _: &BrowseCreationDirectory,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.root_editing {
            return;
        }
        let Some(paths) = self
            .paths
            .clone()
            .filter(|_| !self.settings_readonly() && self.settings_client.is_some())
        else {
            self.show_operation_error(tr(cx, "instances.create.directory-unavailable"));
            cx.notify();
            return;
        };
        self.set_creation_directory_editing(true, cx);
        let choice = choose_directory(tr(cx, "settings.minecraft-roots.choose"), cx);
        cx.spawn_in(window, async move |view, cx| {
            Self::apply_directory_choice(view, cx, paths, choice.await)
        })
        .detach();
    }

    fn apply_directory_choice(
        view: WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
        paths: DataRoot,
        choice: Result<Option<PathBuf>, String>,
    ) {
        if let Err(error) = view.update_in(cx, |view, window, cx| {
            view.finish_creation_directory_choice(paths, choice, window, cx)
        }) {
            tracing::debug!(%error, "instance directory picker outlived the creation form");
        }
    }

    fn finish_creation_directory_choice(
        &mut self,
        paths: DataRoot,
        choice: Result<Option<PathBuf>, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.same_creation_scope(&paths) {
            return;
        }
        if let Err(error) = choice {
            self.set_creation_directory_editing(false, cx);
            self.show_operation_error(error);
            return;
        }
        let (Some(client), Ok(Some(path))) = (self.settings_client.as_ref(), choice) else {
            self.set_creation_directory_editing(false, cx);
            return;
        };
        let existing = self
            .settings
            .iter()
            .flat_map(SettingsSnapshot::minecraft_roots)
            .find(|root| root.path() == path)
            .cloned();
        if let Some(root) = existing {
            self.set_creation_directory_editing(false, cx);
            self.select_creation_directory(&root, window, cx);
            return;
        }
        let reply = client.submit(SettingsRequest::AddMinecraftRoot(path));
        submit_window_reply(
            &self.ui,
            "creation-directory-registration",
            reply,
            move |view, result, window, cx| {
                view.finish_creation_directory_registration(paths, result, window, cx)
            },
            window,
            cx,
        );
    }

    fn finish_creation_directory_registration(
        &mut self,
        paths: DataRoot,
        result: Result<Option<EventView<SettingsCommitted>>, SettingsCommandError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.same_creation_scope(&paths) {
            return;
        }
        self.set_creation_directory_editing(false, cx);
        let root = match result {
            Ok(commit) => {
                // The settings owner appends the new registration under the locations lock.
                let root = commit
                    .as_ref()
                    .and_then(|event| event.payload().snapshot().minecraft_roots().last())
                    .cloned();
                self.apply_settings_commit(commit.as_ref(), window, cx);
                root
            }
            Err(error) => {
                self.show_operation_error(error.to_string());
                return;
            }
        };
        if let Some(root) = root {
            self.select_creation_directory(&root, window, cx);
        }
    }

    fn select_creation_directory(
        &mut self,
        root: &MinecraftRoot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let selected = self
            .profile_creation
            .update(cx, |form, cx| form.select_directory(root, window, cx));
        if selected {
            self.operation_feedback = None;
        }
    }

    fn same_creation_scope(&self, paths: &DataRoot) -> bool {
        self.paths
            .as_ref()
            .is_some_and(|active| active.identity() == paths.identity())
    }

    fn set_creation_directory_editing(&mut self, editing: bool, cx: &mut Context<'_, Self>) {
        self.root_editing = editing;
        self.profile_creation
            .update(cx, |form, cx| form.set_directory_editing(editing, cx));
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
            self.show_operation_error(tr(cx, "instances.create.loader.unsupported"));
            cx.notify();
            return;
        };
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        let request = match InstallRequest::for_root(data, target, options, &self.events) {
            Ok(request) => request,
            Err(error) => {
                self.show_operation_error(error.to_string());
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

#[cfg(test)]
#[path = "../../../../../tests/frontend/app/src/panel/profile_creation/destination.rs"]
mod tests;
