// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Data root, paths and settings.

use std::path::PathBuf;

use axlauncher_core::desktop::bootstrap::{
    DataRoot, DataRootError, DataRootRequest, LoadedDataRoot, load_data_root,
};
use axlauncher_core::desktop::launching::DEFAULT_GAME_LANGUAGE;
use axlauncher_core::desktop::settings::{
    SettingsClient, SettingsCommandError, SettingsRequest, SettingsSnapshot, ThemeChoice,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, ButtonVariants, Context, Disableable, ElementId, Entity,
    GroupBox, Hsla, Input, InputEvent, InputState, IntoElement, Label, Switch, Window, h_flex,
    v_flex,
};

use crate::i18n::tr;
use crate::ui_scheduler::submit_latest_window_reply;
use crate::{describe_origin, palette_for};

use super::RootView;

mod language;
mod minecraft_roots;
mod root_init;
pub(super) mod settings_commands;
mod state;
mod workspace;
pub(super) use language::LanguagePicker;
pub(super) use root_init::RootInit;
pub(super) use state::{EnvironmentFeedback, GameLanguageField};

fn path_row(index: usize, label: &str, path: &std::path::Path, muted: Hsla) -> AnyElement {
    h_flex()
        .items_start()
        .gap_4()
        .child(
            Label::new(label)
                .id(ElementId::named_usize("environment-label", index))
                .w_32()
                .flex_shrink_0()
                .text_xs()
                .text_color(muted),
        )
        .child(
            Label::new(path.display().to_string())
                .id(ElementId::named_usize("environment-value", index))
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(muted),
        )
        .into_any_element()
}

pub(super) fn settings_appearance(settings: Option<&SettingsSnapshot>) -> (ThemeChoice, &str) {
    settings.map_or((ThemeChoice::default(), ""), |settings| {
        (settings.theme(), settings.default_game_language())
    })
}

fn environment_paths(data: Option<&DataRoot>, muted: Hsla, cx: &App) -> Vec<AnyElement> {
    let Some(summary) = data.map(SettingsClient::data_directory_summary) else {
        return Vec::new();
    };
    [
        (tr(cx, "settings.paths.root"), summary.root()),
        (tr(cx, "settings.workspace.label"), summary.workspace()),
        (tr(cx, "settings.paths.profiles"), summary.profiles()),
        (tr(cx, "settings.paths.game"), summary.game_root()),
        (tr(cx, "settings.paths.versions"), summary.versions()),
        (tr(cx, "settings.paths.libraries"), summary.libraries()),
        (tr(cx, "settings.paths.assets"), summary.assets()),
        (tr(cx, "settings.paths.settings"), summary.settings_file()),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (label, path))| path_row(index, label, path, muted))
    .collect()
}

impl RootView {
    pub(super) fn new_game_language_field(
        game_language: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> GameLanguageField {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(DEFAULT_GAME_LANGUAGE)
                .default_value(game_language.to_owned())
        });
        cx.subscribe(&input, Self::game_language_changed).detach();
        GameLanguageField::new(input)
    }

    fn game_language_changed(
        &mut self,
        _: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            self.environment_feedback.clear();
            cx.notify();
        }
    }

    pub(super) fn render_environment(
        &mut self,
        language_picker: impl IntoElement,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let paths = environment_paths(self.paths.as_ref(), muted, cx);
        let read_only = self.settings_readonly();
        let language = self.game_language.value(cx);
        let save_disabled = read_only
            || self.settings.as_ref().is_some_and(|settings| {
                settings.theme() == self.theme
                    && language.trim() == settings.default_game_language()
            });

        GroupBox::new()
            .id("environment")
            .title(
                Label::new(tr(cx, "settings.title"))
                    .text_sm()
                    .text_color(muted),
            )
            .child(
                v_flex()
                    .gap_3()
                    .child(language_picker)
                    .child(self.root_controls(cx))
                    .child(self.workspace_controls(read_only, cx))
                    .child(self.minecraft_root_controls(read_only, cx))
                    .children(paths)
                    .child(self.settings_controls(cx, read_only, save_disabled))
                    .child(
                        Label::new(format!("settings.json: {}", self.settings_origin(cx)))
                            .text_xs()
                            .text_color(muted),
                    )
                    .children(self.environment_feedback.render(cx))
                    .when(self.paths.is_none(), |column| {
                        column.child(
                            Label::new(tr(cx, "settings.data-directory.hint"))
                                .text_xs()
                                .text_color(muted),
                        )
                    }),
            )
            .into_any_element()
    }

    fn root_controls(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        h_flex()
            .gap_3()
            .child(
                Input::new(&self.root_input)
                    .id("environment-root-input")
                    .aria_label(tr(cx, "settings.data-directory.label"))
                    .min_w_0()
                    .flex_1(),
            )
            .child(
                Button::new("environment-apply")
                    .label(tr(cx, "settings.data-directory.apply"))
                    .primary()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.apply_root(window, cx);
                    })),
            )
            .into_any_element()
    }

    fn settings_controls(
        &self,
        cx: &mut Context<'_, Self>,
        read_only: bool,
        save_disabled: bool,
    ) -> AnyElement {
        v_flex()
            .gap_3()
            .child(
                Switch::new("theme-switch")
                    .self_start()
                    .checked(self.theme == ThemeChoice::Light)
                    .label(tr(cx, "settings.theme.light"))
                    .on_change(cx.listener(|this, light, _window, cx| {
                        this.toggle_theme(*light, cx);
                    })),
            )
            .child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .items_end()
                    .child(
                        v_flex()
                            .gap_1()
                            .w_48()
                            .child(Label::new(tr(cx, "settings.game-language.label")).text_sm())
                            .child(self.game_language.render(read_only, cx)),
                    )
                    .child(
                        Button::new("settings-save")
                            .label(tr(cx, "settings.save"))
                            .disabled(save_disabled)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_settings(window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn settings_origin(&self, cx: &App) -> String {
        self.settings
            .as_ref()
            .map(|settings| describe_origin(settings.origin(), cx))
            .unwrap_or_else(|| tr(cx, "settings.origin.not-loaded").to_string())
    }

    pub(super) fn reload(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        self.request_data_root(DataRootRequest::Reload(paths), window, cx);
    }

    pub(super) fn record_data_root(&mut self) {
        match &self.paths {
            Some(paths) => self
                .activity
                .info(format!("Data root: {}", paths.identity().display())),
            None => self.activity.error("Data root unknown"),
        }
    }

    pub(super) fn apply_root(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let root = PathBuf::from(self.root_input.read(cx).value().trim());
        let request = DataRootRequest::Select {
            previous: self.paths.clone(),
            root,
        };
        self.request_data_root(request, window, cx);
    }

    fn request_data_root(
        &mut self,
        request: DataRootRequest,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.environment_feedback.clear();
        self.memory_edits.invalidate();
        let reply = load_data_root(&self.events, request.clone());
        submit_latest_window_reply(
            &self.ui,
            "load-data-root",
            reply,
            move |view, result, window, cx| view.finish_data_root(request, result, window, cx),
            window,
            cx,
        );
        cx.notify();
    }

    pub(in crate::panel) fn finish_data_root(
        &mut self,
        request: DataRootRequest,
        result: Result<LoadedDataRoot, DataRootError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let loaded = match result {
            Ok(loaded) => loaded,
            Err(error) => {
                let message = error.to_string();
                self.environment_feedback.show_error(message.clone());
                self.activity.error(message);
                return;
            }
        };
        if !self.apply_loaded(loaded, window, cx) {
            self.request_data_root(request, window, cx);
            return;
        }
        if matches!(request, DataRootRequest::Reload(_)) {
            self.activity.info("Reloaded settings and instances");
        } else {
            self.record_data_root();
        }
    }

    pub(super) fn save_settings(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(service) = self.settings_client.clone() else {
            self.environment_feedback
                .show_error(tr(cx, "settings.data-directory.required"));
            cx.notify();
            return;
        };
        let Some(settings) = self.settings.as_ref() else {
            self.environment_feedback
                .show_error(tr(cx, "settings.load-error"));
            cx.notify();
            return;
        };

        let raw_language = self.game_language.value(cx);
        let language_changed = raw_language.trim() != settings.default_game_language();
        let theme = (settings.theme() != self.theme).then_some(self.theme);
        let language = language_changed.then(|| raw_language.to_string());
        self.submit_settings(
            settings_commands::ENVIRONMENT,
            service.submit(SettingsRequest::Environment {
                theme,
                default_game_language: language,
            }),
            Self::apply_environment_save,
            window,
            cx,
        );
        cx.notify();
    }

    fn apply_environment_save(
        &mut self,
        result: Result<(), SettingsCommandError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match result {
            Ok(()) => {
                let language = self
                    .settings
                    .as_ref()
                    .map_or("", |saved| saved.default_game_language());
                self.game_language
                    .sync_saved(language, language, window, cx);
                self.environment_feedback.show_saved(cx);
                self.activity.success("Saved settings");
            }
            Err(SettingsCommandError::InvalidGameLanguage) => {
                self.environment_feedback.clear();
                self.environment_feedback
                    .show_error(tr(cx, "settings.game-language.invalid"));
            }
            Err(error) => {
                let message = error.to_string();
                self.environment_feedback.show_error(message.clone());
                self.activity
                    .error(format!("Settings save failed: {message}"));
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_theme(&mut self, light: bool, cx: &mut Context<'_, Self>) {
        self.theme = if light {
            ThemeChoice::Light
        } else {
            ThemeChoice::Dark
        };
        palette_for(self.theme).apply(cx);
        self.environment_feedback.clear();
        cx.notify();
    }
}
