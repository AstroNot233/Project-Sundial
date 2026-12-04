// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Applying a settings snapshot to the panels that render it.

use axlauncher_core::desktop::settings::SettingsCommitted;
use axlauncher_core::event::EventEnvelope;
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::{AppContext, Context, Entity, InputState, Window};

use super::super::super::RootView;
use crate::i18n::tr;
use crate::palette_for;

impl RootView {
    pub(in crate::panel) fn apply_settings_commit(
        &mut self,
        commit: Option<&EventEnvelope<SettingsCommitted>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(commit) = commit else {
            return;
        };
        let metadata = commit.metadata();
        let Some(version) = metadata.state_version else {
            return;
        };
        if self
            .last_settings_commit
            .is_some_and(|(scope, applied)| scope != metadata.scope || version <= applied)
        {
            return;
        }
        let saved = commit.payload().snapshot();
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
            self.invalidate_inspection();
        }
        let selected = saved.launcher_language();
        self.last_settings_commit = Some((metadata.scope, version));
        self.set_settings(Some(saved.clone()), cx);
        self.apply_launcher_language(selected, window, cx);
        self.reload_sources(window, cx);
    }

    pub(in crate::panel) fn new_root_input(
        paths: Option<&DataDir>,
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

    pub(in crate::panel) fn data_root_text(paths: Option<&DataDir>) -> String {
        paths.map_or_else(String::new, |paths| {
            paths.path(DataPath::Root).display().to_string()
        })
    }
}
