// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_core::desktop::settings::{SettingsRequest, SettingsSnapshot};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Button, Context, Disableable, Entity, Input, InputState, IntoElement, Label,
    Window, h_flex, v_flex,
};

use crate::{i18n::tr, panel::RootView};

fn workspace_text(settings: Option<&SettingsSnapshot>) -> String {
    settings
        .and_then(SettingsSnapshot::workspace)
        .map_or_else(String::new, |path| path.display().to_string())
}

impl RootView {
    pub(in crate::panel) fn new_workspace_input(
        settings: Option<&SettingsSnapshot>,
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

    pub(super) fn workspace_controls(&self, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        if !self
            .settings_client
            .as_ref()
            .is_some_and(|client| client.can_select_workspace())
        {
            return None;
        }
        let read_only = self
            .settings
            .as_ref()
            .is_none_or(SettingsSnapshot::is_read_only);
        let label = tr(cx, "settings.workspace.label");
        let using_default = self
            .settings
            .as_ref()
            .and_then(SettingsSnapshot::workspace)
            .is_none();
        Some(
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
                                .label(tr(cx, "settings.workspace.apply"))
                                .disabled(read_only)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let text =
                                        this.workspace_input.read(cx).value().trim().to_owned();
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
                .into_any_element(),
        )
    }

    fn save_workspace(
        &mut self,
        selected: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(client) = self.settings_client.as_ref().filter(|client| {
            client.can_select_workspace()
                && self
                    .settings
                    .as_ref()
                    .is_some_and(|settings| !settings.is_read_only())
        }) else {
            return;
        };
        let reply = client.submit(SettingsRequest::Workspace(selected.map(Path::to_path_buf)));
        self.submit_settings(
            "settings.workspace",
            reply,
            Self::apply_environment_save,
            window,
            cx,
        );
    }
}
