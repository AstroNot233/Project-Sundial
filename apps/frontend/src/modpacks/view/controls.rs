// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{io, path::PathBuf};

use axlauncher_core::desktop::modpacks::{DesktopModpacks, ModpackInspectView, ModpackOptionView};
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

pub(super) fn preview_title(pack: &ModpackInspectView) -> String {
    if pack.version().is_empty() {
        return pack.name().to_owned();
    }
    format!("{} · {}", pack.name(), pack.version())
}

pub(super) fn game_details(pack: &ModpackInspectView, cx: &App) -> String {
    let loader = pack.loader().map_or_else(
        || tr(cx, "modpacks.vanilla").to_owned(),
        |(kind, version)| format!("{kind} {version}"),
    );
    format!(
        "{} · Minecraft {} · {loader}",
        pack.source_label(),
        pack.minecraft_version()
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
    file: &ModpackOptionView,
    checked: bool,
    busy: bool,
    change: impl Fn(&(String, bool), &mut Window, &mut App) + 'static,
) -> Checkbox {
    let id = file.id().to_owned();
    let label = SharedString::from(file.label().to_owned());
    Checkbox::new(ElementId::Name(SharedString::from(id.clone())))
        .label(label.clone())
        .tooltip(label)
        .checked(checked)
        .disabled(busy)
        .on_change(move |checked, window, cx| change(&(id.clone(), *checked), window, cx))
}

pub(super) async fn inspect_path(
    path: Result<Option<PathBuf>, String>,
    executor: BackgroundExecutor,
) -> Result<Option<ModpackInspectView>, String> {
    let Some(path) = path? else { return Ok(None) };
    executor
        .spawn(async move {
            DesktopModpacks::inspect(&path)
                .map(Some)
                .map_err(|error| error.to_string())
        })
        .await
}
