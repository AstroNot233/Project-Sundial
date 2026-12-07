// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_core::desktop::settings::{
    PendingWorkspace, SettingsRequest, SettingsSnapshot, WorkspaceAction, WorkspaceStage,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Button, Context, Disableable, Entity, Input, InputState, IntoElement, Label,
    Window, h_flex, v_flex,
};

use crate::{
    i18n::{interpolate, tr},
    panel::RootView,
};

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
        let settings = self.settings.as_ref();
        let pending = settings.and_then(SettingsSnapshot::pending_workspace);
        let using_default = self
            .settings
            .as_ref()
            .and_then(SettingsSnapshot::workspace)
            .is_none()
            && pending.is_none();
        Some(
            v_flex()
                .gap_2()
                .child(Label::new(label).text_sm())
                .child(self.workspace_entry(label, read_only, using_default, cx))
                .children(pending.map(|pending| self.workspace_pending(pending, read_only, cx)))
                .into_any_element(),
        )
    }

    fn workspace_entry(
        &self,
        label: &'static str,
        read_only: bool,
        using_default: bool,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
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
                    .on_click(cx.listener(|view, _, window, cx| {
                        let text = view.workspace_input.read(cx).value().trim().to_owned();
                        view.save_workspace(Some(Path::new(&text)), window, cx);
                    })),
            )
            .child(
                Button::new("workspace-reset")
                    .label(tr(cx, "settings.workspace.default"))
                    .disabled(read_only || using_default)
                    .on_click(
                        cx.listener(|view, _, window, cx| view.save_workspace(None, window, cx)),
                    ),
            )
            .into_any_element()
    }

    fn workspace_pending(
        &self,
        pending: &PendingWorkspace,
        read_only: bool,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let destination = pending.to().display().to_string();
        let current = pending.from().display().to_string();
        let key = match (pending.action(), pending.stage()) {
            (_, WorkspaceStage::Cleanup) => "settings.workspace.cleanup-pending",
            (WorkspaceAction::Move, _) => "settings.workspace.move-pending",
            (WorkspaceAction::Switch, _) => "settings.workspace.switch-pending",
        };
        let notice = interpolate(
            tr(cx, key),
            &[("destination", &destination), ("current", &current)],
        );
        let cancel = (pending.stage() == WorkspaceStage::Requested).then(|| {
            Button::new("workspace-cancel-pending")
                .label(tr(cx, "settings.workspace.cancel-change"))
                .self_start()
                .disabled(read_only)
                .on_click(cx.listener(Self::cancel_pending_workspace))
        });
        v_flex()
            .gap_2()
            .child(Label::new(notice).text_sm())
            .children(cancel)
            .into_any_element()
    }

    fn cancel_pending_workspace(
        &mut self,
        _: &axlauncher_ui::ClickEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.submit_workspace(SettingsRequest::CancelWorkspaceChange, window, cx);
    }

    fn save_workspace(
        &mut self,
        selected: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.submit_workspace(
            SettingsRequest::Workspace(selected.map(Path::to_path_buf)),
            window,
            cx,
        );
    }

    fn submit_workspace(
        &mut self,
        request: SettingsRequest,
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
        let reply = client.submit(request);
        self.submit_settings(
            "settings.workspace",
            reply,
            Self::apply_environment_save,
            window,
            cx,
        );
    }
}
