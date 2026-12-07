// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Applying a settings snapshot to the panels that render it.

use axlauncher_core::desktop::bootstrap::{DataRoot, LoadedDataRoot};
use axlauncher_core::desktop::events::EventView;
use axlauncher_core::desktop::instance_model::{InstanceDiscovery, InstanceRoot};
use axlauncher_core::desktop::settings::{SettingsClient, SettingsCommitted, SettingsSnapshot};
use axlauncher_ui::{AppContext, Context, Entity, InputState, Window};

use super::super::super::RootView;
use crate::Loaded;
use crate::i18n::tr;
use crate::palette_for;

impl RootView {
    pub(in crate::panel) fn apply_settings_commit(
        &mut self,
        commit: Option<&EventView<SettingsCommitted>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(commit) = commit else {
            return;
        };
        let (scope, Some(version)) = (commit.scope(), commit.state_version()) else {
            return;
        };
        if self.settings_client.as_ref().map(SettingsClient::scope) != Some(scope)
            || self
                .last_settings_commit
                .is_some_and(|(_, applied)| version <= applied)
        {
            return;
        }
        let payload = commit.payload();
        let saved = payload.snapshot();
        let workspace_changed = self
            .paths
            .as_ref()
            .is_none_or(|paths| paths.workspace() != payload.paths().workspace());
        let roots_changed = self.settings.as_ref().is_none_or(|previous| {
            previous.minecraft_roots().ne(saved.minecraft_roots())
                || previous.workspace() != saved.workspace()
        });
        if workspace_changed || roots_changed {
            self.last_settings_commit = Some((scope, version));
            self.memory_edits.invalidate();
            self.apply_paths(
                crate::Loaded {
                    paths: Some(payload.paths().clone()),
                    settings: Some(saved.clone()),
                    notice: None,
                },
                self.settings_client.clone(),
                window,
                cx,
            );
            return;
        }
        let previous = self.settings.as_ref();
        let language_before = previous.map_or("", |snapshot| snapshot.default_game_language());
        self.game_language
            .sync_saved(language_before, saved.default_game_language(), window, cx);
        if previous.is_none_or(|snapshot| self.theme == snapshot.theme())
            && self.theme != saved.theme()
        {
            self.theme = saved.theme();
            palette_for(self.theme).apply(cx);
        }
        if previous.is_none_or(|snapshot| {
            snapshot.memory() != saved.memory()
                || snapshot.service_sources().fallen_proxy()
                    != saved.service_sources().fallen_proxy()
        }) {
            #[cfg(feature = "dev-tools")]
            self.invalidate_inspection();
        }
        let selected = saved.launcher_language();
        self.last_settings_commit = Some((scope, version));
        self.apply_settings_snapshot(saved, selected, window, cx);
    }

    fn apply_settings_snapshot(
        &mut self,
        saved: &SettingsSnapshot,
        language: axlauncher_core::desktop::settings::LauncherLanguage,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.sync_download_limits(saved, window, cx);
        self.set_settings(Some(saved.clone()), cx);
        self.apply_launcher_language(language, window, cx);
        self.reload_sources(window, cx);
    }

    pub(in crate::panel) fn new_root_input(
        paths: Option<&DataRoot>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<InputState> {
        let root_text = Self::data_root_text(paths);
        cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr(cx, "settings.data-directory.label"))
                .default_value(root_text)
        })
    }

    pub(in crate::panel) fn data_root_text(paths: Option<&DataRoot>) -> String {
        paths.map_or_else(String::new, |paths| paths.identity().display().to_string())
    }

    pub(in crate::panel) fn apply_loaded(
        &mut self,
        loaded: LoadedDataRoot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let scope = loaded.scope();
        let version = loaded.state_version();
        if self
            .last_settings_commit
            .is_some_and(|(applied_scope, applied)| {
                scope == applied_scope && version < Some(applied)
            })
        {
            return false;
        }
        if !loaded.activate_network_settings(&self.events) {
            return false;
        }
        let (state, settings, instances) = loaded.into_parts();
        self.update_loaded(state, Some(settings), Some(instances), window, cx);
        self.last_settings_commit = version.map(|version| (scope, version));
        self.check_instance_directories(cx);
        true
    }

    fn apply_paths(
        &mut self,
        loaded: Loaded,
        settings_client: Option<SettingsClient>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.update_loaded(loaded, settings_client, None, window, cx);
        self.check_instance_directories(cx);
    }

    fn update_loaded(
        &mut self,
        loaded: Loaded,
        settings_client: Option<SettingsClient>,
        instances: Option<Vec<(InstanceRoot, InstanceDiscovery)>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let previous = self.paths.as_ref();
        let current = loaded.paths.as_ref();
        let same_data = previous.map(DataRoot::identity) == current.map(DataRoot::identity);
        let same_instances = previous.map(DataRoot::profiles) == current.map(DataRoot::profiles);
        let previous_selection = (same_instances || same_data)
            .then(|| self.selected_instance_id())
            .flatten();
        if !same_data {
            self.ui.cancel_pending();
            self.instance_subscriptions.clear();
            self.last_settings_commit = None;
            self.root_editing = false;
        }
        self.paths = loaded.paths;
        self.settings_client = settings_client;
        self.discover
            .update(cx, |view, cx| view.set_paths(self.paths.clone(), cx));
        if !same_data {
            self.bind_account_events(cx);
        }
        self.sync_modpack_root(same_data && same_instances, cx);
        let language = loaded
            .settings
            .as_ref()
            .map(|settings| settings.launcher_language())
            .unwrap_or_default();
        self.set_settings(loaded.settings, cx);
        self.configure_instance_destinations(window, cx);
        self.bind_instance_events(cx);
        self.apply_launcher_language(language, window, cx);
        self.accounts.update(cx, |accounts, cx| {
            accounts.reload(self.paths.as_ref(), same_data, window, cx)
        });
        self.reload_sources(window, cx);
        self.notice = loaded.notice;
        self.theme = self
            .settings
            .as_ref()
            .map(|settings| settings.theme())
            .unwrap_or_default();
        self.environment_feedback.clear();
        self.java
            .update(cx, |panel, cx| panel.reload(self.paths.clone(), cx));
        let game_language = self
            .settings
            .as_ref()
            .map(|settings| settings.default_game_language().to_owned())
            .unwrap_or_default();
        self.game_language.set_value(game_language, window, cx);
        if let Some(instances) = instances {
            self.instances
                .replace(instances, same_instances || same_data);
        } else {
            let roots = SettingsSnapshot::instance_roots(self.settings.as_ref());
            self.instances.rebind(roots, same_data, same_instances);
        }
        self.finish_loaded(previous_selection, window, cx);
    }

    fn finish_loaded(
        &mut self,
        previous_selection: Option<axlauncher_core::desktop::instance_model::InstanceId>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.content_surface_is_open() {
            self.sync_content_index(window, cx);
        }
        self.prune_content_cart(cx);
        self.record_loaded_selection(previous_selection);
        #[cfg(feature = "dev-tools")]
        self.invalidate_inspection();

        let root_text = Self::data_root_text(self.paths.as_ref());
        self.root_input
            .update(cx, |state, cx| state.set_value(root_text, window, cx));
        self.refresh_workspace_input(window, cx);
        self.download_limits
            .sync(self.settings.as_ref(), window, cx);
        palette_for(self.theme).apply(cx);
    }

    fn configure_instance_destinations(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.modpack.update(cx, |view, cx| {
            view.configure_roots(self.settings.as_ref(), window, cx)
        });
        self.profile_creation.update(cx, |form, cx| {
            form.configure_roots(self.settings.as_ref(), window, cx)
        });
    }
}
