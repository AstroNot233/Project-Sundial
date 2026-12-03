// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Minecraft version catalog loading and picker labels.

use axlauncher_core::desktop::installation::catalog;
use axlauncher_core::desktop::settings::LauncherLanguage;
use axlauncher_core::install::vanilla::MinecraftCatalog;
use axlauncher_core::mc_version::{JavaVersionKind, classify_java};
use axlauncher_ui::{
    App, AppContext, AsyncWindowContext, Context, SearchableVec, SharedString, WeakEntity, Window,
};

use crate::i18n::{language, text};

use super::{CatalogStatus, Choice, ProfileCreation, nonempty, set_picker};

impl ProfileCreation {
    pub(super) fn load_minecraft_versions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(self.minecraft_status, CatalogStatus::Loading) {
            return;
        }
        self.minecraft_status = CatalogStatus::Loading;
        let options = self.options.clone();
        let task = cx.background_spawn(async move { catalog::minecraft_versions(options) });
        cx.spawn_in(window, async move |view, cx| {
            Self::complete_minecraft_request(view, cx, task.await);
        })
        .detach();
        cx.notify();
    }

    fn set_minecraft_versions(
        &mut self,
        result: Result<MinecraftCatalog, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.minecraft_status = match result {
            Ok(catalog) if catalog.is_empty() => CatalogStatus::Empty,
            Ok(catalog) => {
                let entered = self.manual_game.read(cx).value();
                let selected = initial_value(&catalog, &entered);
                let items = choices(&catalog, language(cx));
                set_picker(&self.minecraft, items, &selected, window, cx);
                self.minecraft_catalog = Some(catalog);
                CatalogStatus::Ready
            }
            Err(error) => CatalogStatus::Failed(error),
        };
        self.load_loader_versions(window, cx);
    }

    pub(super) fn refresh_minecraft_labels(
        &self,
        language: LauncherLanguage,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(catalog) = &self.minecraft_catalog else {
            return;
        };
        let items = choices(catalog, language);
        self.minecraft.update(cx, |picker, cx| {
            picker.set_items(items, window, cx);
        });
    }

    fn complete_minecraft_request(
        view: WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
        result: Result<MinecraftCatalog, String>,
    ) {
        let _ = view.update_in(cx, |view, window, cx| {
            view.set_minecraft_versions(result, window, cx)
        });
    }
}

fn choices(catalog: &MinecraftCatalog, language: LauncherLanguage) -> SearchableVec<Choice> {
    let choices: Vec<Choice> = catalog
        .entries()
        .map(|(id, manifest_type)| {
            let category = text(language, category_key(id, manifest_type));
            Choice::new(id.to_owned(), format!("{id} · {category}"))
        })
        .collect();

    SearchableVec::new(choices)
}

fn initial_value(catalog: &MinecraftCatalog, entered: &str) -> SharedString {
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
