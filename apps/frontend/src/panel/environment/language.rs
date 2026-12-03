// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::settings::{
    LauncherLanguage, SettingsCommandError, SettingsRequest, SettingsSnapshot,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, Context, Entity, IndexPath, IntoElement, Label, Select, SelectEvent, SelectItem,
    SelectState, SharedString, Window, rems, v_flex,
};

use crate::i18n::{interpolate, language, set_language, tr};
use crate::palette_for;

use super::super::RootView;

#[derive(Clone, Copy)]
pub(in crate::panel) struct LanguageOption(LauncherLanguage);

impl SelectItem for LanguageOption {
    type Value = LauncherLanguage;

    fn title(&self) -> SharedString {
        match self.0 {
            LauncherLanguage::English => "English",
            LauncherLanguage::SimplifiedChinese => "简体中文",
        }
        .into()
    }

    fn value(&self) -> &LauncherLanguage {
        &self.0
    }
}

const OPTIONS: [LanguageOption; 2] = [
    LanguageOption(LauncherLanguage::English),
    LanguageOption(LauncherLanguage::SimplifiedChinese),
];

pub(in crate::panel) type LanguagePicker = Entity<SelectState<Vec<LanguageOption>>>;

impl RootView {
    pub(in crate::panel) fn new_language_picker(
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> LanguagePicker {
        let index = OPTIONS.iter().position(|option| option.0 == language(cx));
        let picker =
            cx.new(|cx| SelectState::new(OPTIONS.to_vec(), index.map(IndexPath::new), window, cx));
        cx.subscribe_in(&picker, window, Self::launcher_language_confirmed)
            .detach();
        picker
    }

    fn launcher_language_confirmed(
        &mut self,
        _: &LanguagePicker,
        event: &SelectEvent<Vec<LanguageOption>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let SelectEvent::Confirm(Some(selected)) = event else {
            return;
        };
        self.save_launcher_language(*selected, window, cx);
    }

    pub(in crate::panel) fn render_language_picker(&self, cx: &App) -> impl IntoElement + use<> {
        let label = tr(cx, "settings.launcher-language.label");
        v_flex().gap_1().child(Label::new(label).text_sm()).child(
            Select::new(&self.language_picker)
                .id("launcher-language")
                .accessibility_label(label)
                .w_48()
                .menu_width(rems(12.))
                .disabled(self.settings_readonly()),
        )
    }

    fn save_launcher_language(
        &mut self,
        selected: LauncherLanguage,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.settings_readonly() || language(cx) == selected {
            return;
        }
        let Some(service) = self.settings_client.clone() else {
            return;
        };
        self.submit_settings(
            super::settings_commands::LAUNCHER_LANGUAGE,
            service.submit(SettingsRequest::LauncherLanguage(selected)),
            Self::apply_language_result,
            window,
            cx,
        );
        cx.notify();
    }

    fn apply_language_result(
        &mut self,
        result: Result<SettingsSnapshot, SettingsCommandError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match result {
            Ok(saved) => self.apply_language_save(saved, window, cx),
            Err(error) => {
                self.apply_launcher_language(language(cx), window, cx);
                self.environment_feedback.show_error(interpolate(
                    tr(cx, "settings.launcher-language.save-error"),
                    &[("error", &error.to_string())],
                ));
            }
        }
        cx.notify();
    }

    fn apply_language_save(
        &mut self,
        saved: SettingsSnapshot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(previous) = &self.settings else {
            return;
        };
        self.game_language.sync_saved(
            previous.default_game_language(),
            saved.default_game_language(),
            window,
            cx,
        );
        if self.theme == previous.theme() && self.theme != saved.theme() {
            self.theme = saved.theme();
            palette_for(self.theme).apply(cx);
        }
        if previous.memory() != saved.memory()
            || previous.service_sources().fallen_proxy() != saved.service_sources().fallen_proxy()
        {
            self.invalidate_inspection();
        }
        let selected = saved.launcher_language();
        self.set_settings(Some(saved), cx);
        self.environment_feedback.clear();
        self.apply_launcher_language(selected, window, cx);
        self.reload_sources(window, cx);
    }

    pub(in crate::panel) fn apply_launcher_language(
        &mut self,
        selected: LauncherLanguage,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.sync_language_picker(selected, window, cx);
        if language(cx) == selected {
            return;
        }
        set_language(selected, cx);
        let root_placeholder = tr(cx, "settings.data-directory.label");
        self.root_input.update(cx, |input, cx| {
            input.set_placeholder(root_placeholder, window, cx);
        });
        self.download_sources.refresh_language(window, cx);
        self.profile_creation.update(cx, |form, cx| {
            form.refresh_language(window, cx);
        });
        self.discover
            .update(cx, |view, cx| view.refresh_kind_picker(window, cx));
    }

    fn sync_language_picker(&self, selected: LauncherLanguage, window: &mut Window, cx: &mut App) {
        if self.language_picker.read(cx).selected_value() == Some(&selected) {
            return;
        }
        self.language_picker.update(cx, |picker, cx| {
            picker.set_selected_value(&selected, window, cx);
            cx.notify();
        });
    }
}
