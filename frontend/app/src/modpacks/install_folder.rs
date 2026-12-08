// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_core::desktop::{
    instance_model::InstanceRoot, instance_settings::validate_folder_name, settings::MinecraftRoot,
};
use axlauncher_ui::App;

use crate::i18n::{interpolate, tr};

pub(crate) type TakenFolders = Vec<(InstanceRoot, BTreeSet<String>)>;

pub(crate) fn suggested(
    title: &str,
    taken: &TakenFolders,
    destination: Option<&MinecraftRoot>,
    cx: &App,
) -> String {
    // A short seed leaves room for the numeric suffix when a name is taken.
    const MAX_SEED_BYTES: usize = 220;
    let title = title[..title.floor_char_boundary(MAX_SEED_BYTES)]
        .trim()
        .trim_end_matches('.');
    let seed = if validate_folder_name(title).is_ok() {
        title
    } else {
        tr(cx, "discover.kind.modpack")
    };
    folders_at(taken, destination)
        .map_or_else(|| seed.to_owned(), |folders| suggest_folder(seed, folders))
}

pub(crate) fn validate(
    value: &str,
    taken: &TakenFolders,
    destination: Option<&MinecraftRoot>,
    cx: &App,
) -> Result<String, String> {
    let name = value.trim();
    if name.is_empty() {
        return Err(tr(cx, "modpack-panel.folder-empty").into());
    }
    validate_folder_name(name).map_err(|error| error.to_string())?;
    if let Some(taken) =
        folders_at(taken, destination).filter(|items| items.contains(&name.to_lowercase()))
    {
        return Err(interpolate(
            tr(cx, "modpack-panel.folder-taken"),
            &[("suggestion", &suggest_folder(name, taken))],
        ));
    }
    Ok(name.to_owned())
}

fn folders_at<'a>(
    folders: &'a TakenFolders,
    destination: Option<&MinecraftRoot>,
) -> Option<&'a BTreeSet<String>> {
    let root = destination
        .cloned()
        .map_or(InstanceRoot::Workspace, InstanceRoot::Minecraft);
    folders
        .iter()
        .find_map(|(entry, folders)| (*entry == root).then_some(folders))
}

fn suggest_folder(name: &str, folders: &BTreeSet<String>) -> String {
    if !folders.contains(&name.to_lowercase()) {
        return name.to_owned();
    }
    (2..)
        .map(|number| format!("{name} ({number})"))
        .find(|suggestion| !folders.contains(&suggestion.to_lowercase()))
        .unwrap_or_else(|| name.to_owned())
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/modpacks/install_folder.rs"]
mod tests;
