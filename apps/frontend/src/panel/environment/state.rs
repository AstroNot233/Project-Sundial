// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The environment settings draft and its save feedback.

use axlauncher_ui::prelude::*;
use axlauncher_ui::{ActiveTheme, App, Entity, Input, InputState, Label, SharedString, Window};

use crate::i18n::{self, interpolate, tr};

pub(in crate::panel) struct GameLanguageField(Entity<InputState>);

impl GameLanguageField {
    pub(super) fn new(game_language: Entity<InputState>) -> Self {
        Self(game_language)
    }

    pub(in crate::panel) fn set_value(&self, value: String, window: &mut Window, cx: &mut App) {
        self.0
            .update(cx, |input, cx| input.set_value(value, window, cx));
    }

    pub(super) fn sync_saved(
        &self,
        previous: &str,
        saved: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        if previous != saved && self.value(cx).as_ref() == previous {
            self.set_value(saved.to_owned(), window, cx);
        }
    }

    pub(super) fn refresh_language(&self, window: &mut Window, cx: &mut App) {
        let placeholder = game_language_placeholder(cx);
        self.0.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx);
        });
    }

    pub(super) fn value(&self, cx: &App) -> SharedString {
        self.0.read(cx).value()
    }

    pub(super) fn render(&self, read_only: bool, cx: &App) -> Input {
        Input::new(&self.0)
            .id("default-game-language")
            .aria_label(tr(cx, "settings.game-language.accessibility"))
            .disabled(read_only)
    }
}

#[derive(Default)]
pub(in crate::panel) struct EnvironmentFeedback {
    error: Option<String>,
    notice: Option<String>,
}

impl EnvironmentFeedback {
    pub(in crate::panel) fn clear(&mut self) {
        self.error = None;
        self.notice = None;
    }

    pub(super) fn render(&self, cx: &App) -> impl Iterator<Item = Label> + use<> {
        [
            self.notice
                .clone()
                .map(|notice| Label::new(notice).text_xs().text_color(cx.theme().success)),
            self.error
                .clone()
                .map(|error| Label::new(error).text_xs().text_color(cx.theme().danger)),
        ]
        .into_iter()
        .flatten()
    }

    pub(super) fn show_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    pub(super) fn show_saved(&mut self, cx: &App) {
        self.error = None;
        self.notice = Some(tr(cx, "settings.saved").into());
    }
}

pub(super) fn game_language_placeholder(cx: &App) -> String {
    interpolate(
        tr(cx, "settings.game-language.follow-launcher"),
        &[("code", i18n::language(cx).minecraft_code())],
    )
}
