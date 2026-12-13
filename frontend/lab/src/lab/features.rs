// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Layer order, defaults and names follow the original seed map's feature table.

use super::{Dimension, Feature};
use crate::i18n::tr;
use axlauncher_core::desktop::seed_map::{Layers, Marker};
use axlauncher_ui::App;

/// Structure layers in toolbar order; the spawn toggle follows them in the Overworld.
pub(super) fn choices(dim: Dimension) -> &'static [Feature] {
    match dim {
        Dimension::Overworld => &[
            Feature::SlimeChunk,
            Feature::Village,
            Feature::Outpost,
            Feature::Shipwreck,
            Feature::Monument,
            Feature::Mansion,
            Feature::AncientCity,
            Feature::TrailRuins,
            Feature::TrialChambers,
            Feature::RuinedPortal,
            Feature::Stronghold,
            Feature::DesertPyramid,
            Feature::JungleTemple,
            Feature::SwampHut,
            Feature::Igloo,
            Feature::OceanRuin,
            Feature::BuriedTreasure,
            Feature::Mineshaft,
            Feature::DesertWell,
            Feature::Geode,
            Feature::AbandonedCamp,
        ],
        Dimension::Nether => &[
            Feature::SlimeChunk,
            Feature::RuinedPortal,
            Feature::Fortress,
            Feature::Bastion,
            Feature::NetherFossil,
        ],
        Dimension::End => &[Feature::SlimeChunk, Feature::EndCity, Feature::EndGateway],
    }
}

/// The lightweight starting set: one landmark per dimension plus the spawn point.
pub(super) fn default_layers() -> Layers {
    let mut layers = Layers::default();
    for feature in [
        Feature::Village,
        Feature::RuinedPortal,
        Feature::Stronghold,
        Feature::Fortress,
        Feature::Bastion,
        Feature::EndCity,
        Feature::Spawn,
    ] {
        layers.toggle(feature);
    }
    layers
}

/// Drops selected features that do not generate in `dimension`.
pub(super) fn visible(selected: Layers, dimension: Dimension) -> Layers {
    let mut layers = Layers::default();
    let spawn = (dimension == Dimension::Overworld).then_some(&Feature::Spawn);
    for &feature in choices(dimension).iter().chain(spawn) {
        if selected.contains(feature) {
            layers.toggle(feature);
        }
    }
    layers
}
pub(super) fn label(feature: Feature, cx: &App) -> &'static str {
    let key = match feature {
        Feature::Village => "seed-map.feature.village",
        Feature::Outpost => "seed-map.feature.outpost",
        Feature::Shipwreck => "seed-map.feature.shipwreck",
        Feature::Monument => "seed-map.feature.monument",
        Feature::Mansion => "seed-map.feature.mansion",
        Feature::AncientCity => "seed-map.feature.ancient-city",
        Feature::TrailRuins => "seed-map.feature.trail-ruins",
        Feature::TrialChambers => "seed-map.feature.trial-chambers",
        Feature::RuinedPortal => "seed-map.feature.ruined-portal",
        Feature::Stronghold => "seed-map.feature.stronghold",
        Feature::SlimeChunk => "seed-map.feature.slime-chunk",
        Feature::DesertPyramid => "seed-map.feature.desert-pyramid",
        Feature::JungleTemple => "seed-map.feature.jungle-temple",
        Feature::SwampHut => "seed-map.feature.swamp-hut",
        Feature::Igloo => "seed-map.feature.igloo",
        Feature::OceanRuin => "seed-map.feature.ocean-ruin",
        Feature::BuriedTreasure => "seed-map.feature.buried-treasure",
        Feature::Mineshaft => "seed-map.feature.mineshaft",
        Feature::DesertWell => "seed-map.feature.desert-well",
        Feature::Geode => "seed-map.feature.geode",
        Feature::Fortress => "seed-map.feature.fortress",
        Feature::Bastion => "seed-map.feature.bastion",
        Feature::EndCity => "seed-map.feature.end-city",
        Feature::EndGateway => "seed-map.feature.end-gateway",
        Feature::AbandonedCamp => "seed-map.feature.abandoned-camp",
        Feature::NetherFossil => "seed-map.feature.nether-fossil",
        Feature::Spawn => "seed-map.feature.spawn",
    };
    tr(cx, key)
}

pub(super) fn marker_title(marker: Marker, cx: &App) -> &'static str {
    match marker.ship {
        Some(true) => tr(cx, "seed-map.with-ship"),
        Some(false) => tr(cx, "seed-map.without-ship"),
        None => label(marker.kind, cx),
    }
}
