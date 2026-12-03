// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Loader and build choices for the instance form.

use axlauncher_core::desktop::{catalog, settings::LauncherLanguage};
use axlauncher_core::spi::{LoaderKind, LoaderVersion};
use axlauncher_core::state::profile::Game;
use axlauncher_ui::{SearchableVec, SelectItem, SharedString};

use super::AUTOMATIC;
use crate::i18n::text;

#[derive(Clone)]
pub(super) struct Choice {
    id: SharedString,
    label: SharedString,
}

impl Choice {
    pub(super) fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

impl SelectItem for Choice {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }
}

pub(super) fn loader_choices(language: LauncherLanguage) -> SearchableVec<Choice> {
    let mut choices = SearchableVec::new(vec![Choice::new(
        Game::VANILLA_KIND,
        text(language, "instances.create.loader.vanilla"),
    )]);
    for kind in catalog::supported_loaders() {
        let label = match kind {
            LoaderKind::Fabric => "Fabric",
            LoaderKind::LegacyFabric => "Legacy Fabric",
            LoaderKind::Quilt => "Quilt",
            LoaderKind::Forge => "Forge",
            LoaderKind::NeoForge => "NeoForge",
            LoaderKind::OptiFine => "OptiFine",
        };
        choices.push(Choice::new(kind.as_str(), label));
    }
    choices
}

pub(super) fn loader_build_choices(
    kind: Option<LoaderKind>,
    versions: &[LoaderVersion],
    language: LauncherLanguage,
) -> SearchableVec<Choice> {
    let stability_label = if kind == Some(LoaderKind::Forge) {
        text(language, "instances.create.loader.recommended")
    } else {
        text(language, "instances.create.loader.stable")
    };
    let mut choices = SearchableVec::new(vec![Choice::new(
        AUTOMATIC,
        text(language, "instances.create.loader.automatic"),
    )]);
    for version in versions {
        let label = if version.stable == Some(true) {
            format!("{} · {stability_label}", version.version)
        } else {
            version.version.clone()
        };
        choices.push(Choice::new(version.version.clone(), label));
    }
    choices
}
