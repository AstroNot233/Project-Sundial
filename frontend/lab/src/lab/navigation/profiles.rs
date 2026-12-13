// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Per-release engine capabilities that hide layers, biomes, ores and dimensions it lacks.

use super::{Feature, Lab};
use axlauncher_core::desktop::seed_map::{
    Dimension, Renderer, ores::OreKind, profile::VersionProfile,
};
use axlauncher_ui::{App, AppContext, Context};
use std::collections::HashMap;

/// Releases whose profile is loaded (`Some`) or being requested (`None`).
#[derive(Default)]
pub(super) struct Profiles(HashMap<&'static str, Option<VersionProfile>>);

/// The Nether and End generate biomes from these Cubiomes version codes.
const NETHER_MIN: &str = "1.16";
const END_MIN: &str = "1.9";

impl Lab {
    pub(super) fn version_label(&self, cx: &App) -> Option<&'static str> {
        self.version.read(cx).selected_value().copied()
    }

    pub(super) fn profile(&self, cx: &App) -> Option<&VersionProfile> {
        let version = self.version_label(cx)?;
        self.profiles.0.get(version)?.as_ref()
    }

    /// Requests the selected release's profile once; the map works without it meanwhile.
    pub(super) fn load_profile(&mut self, cx: &mut Context<'_, Self>) {
        let (Some(version), Some(root)) = (self.version_label(cx), self.root.clone()) else {
            return;
        };
        if self.profiles.0.contains_key(version) {
            return;
        }
        self.profiles.0.insert(version, None);
        let job =
            cx.background_spawn(async move { Renderer::acquire(0)?.profile(&root, version).await });
        cx.spawn(async move |view, cx| {
            let loaded = job.await;
            let update = view.update(cx, |lab, cx| lab.profile_loaded(version, loaded, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Seed map closed"));
        })
        .detach();
    }

    fn profile_loaded(
        &mut self,
        version: &'static str,
        loaded: Result<VersionProfile, axlauncher_core::desktop::seed_map::InvalidSlice>,
        cx: &mut Context<'_, Self>,
    ) {
        match loaded {
            Ok(profile) => {
                self.profiles.0.insert(version, Some(profile));
            }
            Err(error) => {
                tracing::warn!(
                    ?error,
                    version,
                    "Could not load the seed map version profile"
                );
                self.profiles.0.remove(version);
            }
        }
        cx.notify();
    }

    /// Whether the selected release generates `feature` in the current dimension.
    pub(super) fn feature_supported(&self, feature: Feature, cx: &App) -> bool {
        if feature == Feature::Spawn {
            return self.dimension == Dimension::Overworld;
        }
        let index = VersionProfile::dimension_index(self.dimension);
        self.profile(cx)
            .and_then(|profile| profile.features.get(index))
            .is_none_or(|mask| mask & feature as u32 != 0)
    }

    pub(super) fn biome_supported(&self, id: u8, cx: &App) -> bool {
        self.profile(cx)
            .is_none_or(|profile| profile.biomes.contains(&id))
    }

    pub(super) fn ore_supported(&self, kind: OreKind, cx: &App) -> bool {
        self.profile(cx)
            .is_none_or(|profile| profile.ores.contains(&kind.index()))
    }

    /// Underground layer bits available in the current dimension.
    pub(super) fn underground_layers(&self, cx: &App) -> u8 {
        let index = VersionProfile::dimension_index(self.dimension);
        self.profile(cx)
            .and_then(|profile| profile.underground.get(index).copied())
            .unwrap_or(0)
    }

    /// Falls back to the Overworld when the selected release lacks the current dimension.
    pub(super) fn fit_dimension(&mut self, cx: &App) {
        if !self.dimension_supported(self.dimension, cx) {
            self.dimension = Dimension::Overworld;
        }
    }

    pub(super) fn dimension_supported(&self, dimension: Dimension, cx: &App) -> bool {
        let Some(version) = self.version_label(cx) else {
            return dimension == Dimension::Overworld;
        };
        let minimum = match dimension {
            Dimension::Overworld => return true,
            Dimension::Nether => NETHER_MIN,
            Dimension::End => END_MIN,
        };
        axlauncher_core::desktop::seed_map::World::new("0", version, Dimension::Overworld, 64)
            .is_ok_and(|world| world.version_code() >= code(minimum))
    }
}

fn code(label: &str) -> i32 {
    axlauncher_core::desktop::seed_map::World::new("0", label, Dimension::Overworld, 64)
        .map_or(i32::MAX, |world| world.version_code())
}
