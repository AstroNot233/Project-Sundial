// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Labels and initial selection for the Minecraft version picker.

use axlauncher_core::install::vanilla::MinecraftCatalog;
use axlauncher_core::mc_version::{JavaVersionKind, classify_java};
use axlauncher_core::state::LauncherLanguage;
use axlauncher_ui::base::input::Search;
use axlauncher_ui::{SearchableVec, SharedString};

use crate::i18n::text;

use super::{Choice, nonempty};

pub(super) fn choices(
    catalog: &MinecraftCatalog,
    language: LauncherLanguage,
) -> SearchableVec<Choice> {
    let choices: Vec<Choice> =
        catalog
            .entries()
            .map(|(id, manifest_type)| {
                let category = text(language, category_key(id, manifest_type));
                Choice::new(id.to_owned(), format!("{id} · {category}"))
            })
            .collect();
    
    SearchableVec::new(choices)
}

pub(super) fn initial_value(catalog: &MinecraftCatalog, entered: &str) -> SharedString {
    nonempty(entered)
        .unwrap_or_else(|| catalog.latest_release())
        .to_owned()
        .into()
}

fn category_key(id: &str, manifest_type: &str) -> &'static str {
    match classify_java(id, Some(manifest_type)).map(|version| version.kind()) {
        Some(JavaVersionKind::Release) => "instances.create.minecraft.type.release",
        Some(JavaVersionKind::Snapshot) => "instances.create.minecraft.type.snapshot",
        Some(JavaVersionKind::PreRelease) => "instances.create.minecraft.type.pre-release",
        Some(JavaVersionKind::ReleaseCandidate) => {
            "instances.create.minecraft.type.release-candidate"
        }
        Some(JavaVersionKind::OldBeta) => "instances.create.minecraft.type.old_beta",
        Some(JavaVersionKind::OldAlpha) => "instances.create.minecraft.type.old_alpha",
        None => "instances.create.minecraft.type.other",
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/frontend/src/panel/profile_creation/minecraft.rs"]
mod tests;
