// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_core::state::{SettingsChange, SettingsData, SettingsOrigin, update_settings};
use axlauncher_core::storage::{DataPath, Directory};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Button, Context, Disableable, Entity, Input, InputState, IntoElement, Label,
    Window, h_flex, v_flex,
};

use crate::{Loaded, i18n::tr, panel::RootView};

fn workspace_text(settings: Option<&SettingsData>) -> String {
    settings
        .and_then(SettingsData::workspace)
        .map_or_else(String::new, |path| path.display().to_string())
}

impl RootView {
    pub(in crate::panel) fn new_workspace_input(
        settings: Option<&SettingsData>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<InputState> {
        let text = workspace_text(settings);
        cx.new(|cx| InputState::new(window, cx).default_value(text))
    }

    pub(in crate::panel) fn refresh_workspace_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let text = workspace_text(self.settings.as_ref());
        self.workspace_input
            .update(cx, |state, cx| state.set_value(text, window, cx));
    }

    pub(super) fn workspace_controls(
        &self,
        read_only: bool,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let label = tr(cx, "settings.workspace.label");
        let using_default = self
            .settings
            .as_ref()
            .and_then(SettingsData::workspace)
            .is_none();
        v_flex()
            .gap_1()
            .child(Label::new(label).text_sm())
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        Input::new(&self.workspace_input)
                            .id("workspace-input")
                            .aria_label(label)
                            .disabled(read_only)
                            .min_w_0()
                            .flex_1(),
                    )
                    .child(
                        Button::new("workspace-apply")
                            .label(tr(cx, "settings.data-directory.apply"))
                            .disabled(read_only)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let text = this.workspace_input.read(cx).value().trim().to_owned();
                                this.save_workspace(Some(Path::new(&text)), window, cx);
                            })),
                    )
                    .child(
                        Button::new("workspace-reset")
                            .label(tr(cx, "settings.workspace.default"))
                            .disabled(read_only || using_default)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_workspace(None, window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn save_workspace(
        &mut self,
        selected: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(mut paths) = self.paths.clone().filter(|_| !self.settings_readonly()) else {
            return;
        };
        let saved = paths
            .set_directory(Directory::Workspace, selected)
            .map_err(|error| error.to_string())
            .and_then(|()| {
                let workspace = selected.map(|_| paths.path(DataPath::Workspace).to_path_buf());
                update_settings(paths.path(DataPath::Root), |data| {
                    data.apply_change(SettingsChange::Workspace(workspace));
                })
                .map_err(|error| error.to_string())
            });
        match saved {
            Ok(data) => {
                self.memory_edits.invalidate();
                self.apply_loaded(
                    Loaded {
                        paths: Some(paths),
                        settings: Some(data),
                        origin: Some(SettingsOrigin::Stored),
                        notice: None,
                    },
                    window,
                    cx,
                );
                self.environment_feedback.show_saved(cx);
            }
            Err(error) => self.environment_feedback.show_error(error),
        }
        cx.notify();
    }
}
