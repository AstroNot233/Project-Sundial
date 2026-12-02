// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::instance_model::registrations::RootSettings;
use axlauncher_core::state::{MinecraftRoot, SettingsData, SettingsError};
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Button, ButtonVariants, Context, Disableable, IntoElement, Label, Sizable, Window,
    h_flex, v_flex,
};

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
        let roots = self.settings.iter().flat_map(SettingsData::minecraft_roots);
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
                        view.edit_minecraft_roots(window, cx, move |data| {
                            RootSettings::new(data).remove(id)
                        });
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
            let _ =
                view.update_in(cx, |view, window, cx| {
                    view.root_editing = false;
                    if view.paths.as_ref().is_some_and(|active| {
                        active.path(DataPath::Root) == paths.path(DataPath::Root)
                    }) {
                        match outcome {
                            Ok(Some(path)) => view.edit_minecraft_roots(window, cx, move |data| {
                                RootSettings::new(data).register(&path)
                            }),
                            Ok(None) => (),
                            Err(error) => view.environment_feedback.show_error(error),
                        }
                    }
                    cx.notify();
                });
        })
        .detach();
        cx.notify();
    }

    fn edit_minecraft_roots(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        edit: impl FnOnce(&DataDir) -> Result<SettingsData, SettingsError> + Send + 'static,
    ) {
        let Some(paths) = self
            .paths
            .clone()
            .filter(|_| !self.settings_readonly() && !self.root_editing)
        else {
            return;
        };
        self.root_editing = true;
        let root = paths.path(DataPath::Root).to_path_buf();
        let request = cx.background_spawn(async move { edit(&paths) });
        cx.spawn_in(window, async move |view, cx| {
            let result = request.await;
            let _ = view.update_in(cx, |view, window, cx| {
                view.root_editing = false;
                if view
                    .paths
                    .as_ref()
                    .is_some_and(|active| active.path(DataPath::Root) == root)
                {
                    match result {
                        Ok(_) => {
                            view.reload(window, cx);
                            view.environment_feedback.show_saved(cx);
                        }
                        Err(error) => view.environment_feedback.show_error(error.to_string()),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
