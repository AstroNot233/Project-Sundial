// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::settings::{
    DesktopSettings, MinecraftRoot, SettingsCommandError, SettingsSnapshot,
};
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Button, ButtonVariants, Context, Disableable, IntoElement, Label, Sizable, Window,
    h_flex, v_flex,
};
use std::path::{Path, PathBuf};

use crate::{
    file_picker::choose_directory,
    i18n::{interpolate, tr},
    panel::RootView,
};

impl RootView {
    pub(super) fn minecraft_root_controls(
        &self,
        read_only: bool,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let roots = self
            .settings
            .iter()
            .flat_map(SettingsSnapshot::minecraft_roots);
        let title = Label::new(tr(cx, "settings.minecraft-roots.title")).text_sm();
        let disabled = read_only || self.root_editing;
        let add = Button::new("add-minecraft-root")
            .small()
            .label(tr(cx, "settings.minecraft-roots.add"))
            .disabled(disabled)
            .on_click(cx.listener(|view, _, window, cx| view.choose_minecraft_root(window, cx)));
        v_flex()
            .gap_1()
            .child(h_flex().justify_between().gap_3().child(title).child(add))
            .children(roots.map(|root| Self::minecraft_root_row(root, disabled, cx)))
            .into_any_element()
    }

    fn minecraft_root_row(
        root: &MinecraftRoot,
        disabled: bool,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let root = root.clone();
        let path = root.path().display().to_string();
        let id = root.id();
        let remove_name = interpolate(
            tr(cx, "settings.minecraft-roots.remove-name"),
            &[("path", &path)],
        );
        h_flex()
            .justify_between()
            .gap_3()
            .child(
                Label::new(path)
                    .id(format!("minecraft-root-{id}"))
                    .text_xs()
                    .flex_1()
                    .min_w_0(),
            )
            .child(
                Button::new(format!("remove-minecraft-root-{id}"))
                    .small()
                    .ghost()
                    .label(tr(cx, "settings.minecraft-roots.remove"))
                    .accessibility_label(remove_name)
                    .disabled(disabled)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.remove_minecraft_root(&root, window, cx);
                    })),
            )
            .into_any_element()
    }

    fn choose_minecraft_root(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(paths) = self
            .paths
            .clone()
            .filter(|_| !self.settings_readonly() && !self.root_editing)
        else {
            return;
        };
        self.root_editing = true;
        let choice = choose_directory(tr(cx, "settings.minecraft-roots.choose"), cx);
        cx.spawn_in(window, async move |view, cx| {
            let outcome = choice.await;
            Self::apply_root_choice(view, cx, paths, outcome);
        })
        .detach();
        cx.notify();
    }

    fn edit_minecraft_roots(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        edit: impl FnOnce(&DesktopSettings) -> Result<SettingsSnapshot, SettingsCommandError>
        + Send
        + 'static,
    ) {
        let Some((paths, service)) = self
            .paths
            .as_ref()
            .zip(self.settings_service.clone())
            .filter(|_| !self.settings_readonly() && !self.root_editing)
        else {
            return;
        };
        self.root_editing = true;
        let root = paths.path(DataPath::Root).to_path_buf();
        let request = cx.background_spawn(async move { edit(&service) });
        cx.spawn_in(window, async move |view, cx| {
            let result = request.await;
            Self::apply_root_edit(view, cx, root, result);
        })
        .detach();
        cx.notify();
    }
    fn remove_minecraft_root(
        &mut self,
        root: &MinecraftRoot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let id = root.id();
        self.edit_minecraft_roots(window, cx, move |service| {
            service.roots().remove_minecraft_root(id)
        });
    }

    fn current_data_root(&self, expected: &Path) -> bool {
        self.paths
            .as_ref()
            .is_some_and(|active| active.path(DataPath::Root) == expected)
    }

    fn apply_root_choice(
        view: axlauncher_ui::WeakEntity<Self>,
        cx: &mut axlauncher_ui::AsyncWindowContext,
        paths: DataDir,
        outcome: Result<Option<PathBuf>, String>,
    ) {
        if let Err(error) = view.update_in(cx, |view, window, cx| {
            view.finish_root_choice(paths.path(DataPath::Root), outcome, window, cx)
        }) {
            tracing::debug!(%error, "Could not apply the Minecraft root picker result");
        }
    }

    fn finish_root_choice(
        &mut self,
        root: &Path,
        outcome: Result<Option<PathBuf>, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.root_editing = false;
        cx.notify();
        if !self.current_data_root(root) {
            return;
        }
        match outcome {
            Ok(Some(path)) => self.edit_minecraft_roots(window, cx, move |service| {
                service.roots().register_minecraft_root(&path)
            }),
            Ok(None) => (),
            Err(error) => self.environment_feedback.show_error(error),
        }
    }

    fn apply_root_edit(
        view: axlauncher_ui::WeakEntity<Self>,
        cx: &mut axlauncher_ui::AsyncWindowContext,
        root: PathBuf,
        result: Result<SettingsSnapshot, SettingsCommandError>,
    ) {
        if let Err(error) = view.update_in(cx, |view, window, cx| {
            view.finish_root_edit(&root, result, window, cx)
        }) {
            tracing::warn!(%error, "Could not report the Minecraft root edit result");
        }
    }

    fn finish_root_edit(
        &mut self,
        root: &Path,
        result: Result<SettingsSnapshot, SettingsCommandError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.root_editing = false;
        cx.notify();
        if !self.current_data_root(root) {
            return;
        }
        match result {
            Ok(_) => {
                self.reload(window, cx);
                self.environment_feedback.show_saved(cx);
            }
            Err(error) => self.environment_feedback.show_error(error.to_string()),
        }
    }
}
