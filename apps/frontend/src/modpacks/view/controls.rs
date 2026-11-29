// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{io, path::PathBuf};

use axlauncher_modpack::{OptionId, OptionalFile, Pack};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, App, BackgroundExecutor, Checkbox, Disableable, ElementId, Entity, Input,
    InputState, IntoElement, Label, SharedString, Window, v_flex,
};

use crate::i18n::tr;

pub(super) fn folder_field(
    input: &Entity<InputState>,
    disabled: bool,
    error: Option<&io::Error>,
    cx: &App,
) -> impl IntoElement + use<> {
    let label = tr(cx, "modpacks.folder-name");
    v_flex()
        .gap_1()
        .child(Label::new(label).text_sm())
        .child(
            Input::new(input)
                .id("modpack-folder-name")
                .aria_label(label)
                .disabled(disabled),
        )
        .when_some(error, |field, error| {
            field.child(
                Label::new(error.to_string())
                    .text_sm()
                    .text_color(cx.theme().danger),
            )
        })
}

pub(super) fn data_pack_notice(cx: &App) -> Label {
    Label::new(tr(cx, "modpacks.datapacks"))
}

pub(super) fn preview_title(pack: &Pack) -> String {
    if pack.version().is_empty() {
        return pack.name().into();
    }
    format!("{} · {}", pack.name(), pack.version())
}

pub(super) fn game_details(pack: &Pack, cx: &App) -> String {
    let game = pack.game();
    let loader = game.loader().map_or_else(
        || tr(cx, "modpacks.vanilla").to_owned(),
        |(kind, version)| format!("{kind} {version}"),
    );
    format!(
        "{} · Minecraft {} · {loader}",
        pack.source().label(),
        game.minecraft()
    )
}

pub(super) fn restricted_download_option(
    cx: &App,
    automatic: bool,
    busy: bool,
    change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Checkbox {
    Checkbox::new("modpack-auto-download-restricted")
        .label(tr(cx, "modpacks.automatic-restricted"))
        .checked(automatic)
        .disabled(busy)
        .on_change(change)
}

pub(super) fn option_checkbox(
    file: &OptionalFile,
    checked: bool,
    busy: bool,
    change: impl Fn(&(OptionId, bool), &mut Window, &mut App) + 'static,
) -> Checkbox {
    let id = file.id().clone();
    let label = SharedString::from(file.label().to_owned());
    Checkbox::new(ElementId::Name(SharedString::from(id.key().to_owned())))
        .label(label.clone())
        .tooltip(label)
        .checked(checked)
        .disabled(busy)
        .on_change(move |checked, window, cx| change(&(id.clone(), *checked), window, cx))
}

pub(super) async fn inspect_path(
    path: Result<Option<PathBuf>, String>,
    executor: BackgroundExecutor,
) -> Result<Option<Pack>, String> {
    let Some(path) = path? else { return Ok(None) };
    executor
        .spawn(async move { crate::modpacks::service::inspect(&path).map(Some) })
        .await
}
