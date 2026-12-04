// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Minecraft version catalog loading and picker labels.

use axlauncher_core::desktop::launching::{self, MinecraftCatalog, MinecraftVersionKind};
use axlauncher_core::desktop::settings::LauncherLanguage;
use axlauncher_ui::{
    App, AsyncWindowContext, Context, SearchableVec, SharedString, WeakEntity, Window,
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
        let reply = launching::minecraft_versions(&self.events, self.options.clone());
        cx.spawn_in(window, async move |view, cx| {
            Self::complete_minecraft_request(
                view,
                cx,
                reply.await.map_err(|error| error.to_string()),
            );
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
        .map(|(id, kind)| {
            let category = text(language, category_key(kind));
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

fn category_key(kind: MinecraftVersionKind) -> &'static str {
    match kind {
        MinecraftVersionKind::Release => "instances.create.minecraft.type.release",
        MinecraftVersionKind::Snapshot => "instances.create.minecraft.type.snapshot",
        MinecraftVersionKind::PreRelease => "instances.create.minecraft.type.pre-release",
        MinecraftVersionKind::ReleaseCandidate => {
            "instances.create.minecraft.type.release-candidate"
        }
        MinecraftVersionKind::OldBeta => "instances.create.minecraft.type.old_beta",
        MinecraftVersionKind::OldAlpha => "instances.create.minecraft.type.old_alpha",
        MinecraftVersionKind::Other => "instances.create.minecraft.type.other",
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/frontend/src/panel/profile_creation/minecraft.rs"]
mod tests;
