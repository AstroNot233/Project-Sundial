// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_network::UnimplementedNetwork;
use axlauncher_spi::LoaderKind;
use axlauncher_storage::GameDir;

use crate::desktop::instance_model::GameDescriptor;

pub(super) struct ProcessorCheck {
    minecraft: String,
    kind: LoaderKind,
    build: String,
}

impl ProcessorCheck {
    pub(super) fn new(game: &GameDescriptor<'_>) -> Option<Self> {
        let loader = game.loader()?;
        let kind = LoaderKind::parse(loader.kind())?;
        if !matches!(kind, LoaderKind::Forge | LoaderKind::NeoForge) {
            return None;
        }
        Some(Self {
            minecraft: game.base()?.to_owned(),
            kind,
            build: loader.build()?.to_owned(),
        })
    }

    pub(super) fn verify(&self, game: &GameDir, folder: &str) -> Result<(), String> {
        let provider = axlauncher_loader::provider(UnimplementedNetwork, self.kind)
            .map_err(|error| error.to_string())?;
        let installers =
            axlauncher_loader::installer_candidates(self.kind, &self.minecraft, &self.build);
        axlauncher_install::processors::InstallerCache::new(game).verify(
            folder,
            &self.minecraft,
            &provider,
            &installers,
        )
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/launching/processor_check.rs"]
mod tests;
