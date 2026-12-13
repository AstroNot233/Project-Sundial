// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Map features as engine bit flags, and the set of layers a map draws.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u32)]
pub enum Feature {
    Village = 1 << 0,
    Outpost = 1 << 1,
    Shipwreck = 1 << 2,
    Monument = 1 << 3,
    Mansion = 1 << 4,
    AncientCity = 1 << 5,
    TrailRuins = 1 << 6,
    TrialChambers = 1 << 7,
    RuinedPortal = 1 << 8,
    Stronghold = 1 << 9,
    SlimeChunk = 1 << 10,
    DesertPyramid = 1 << 11,
    JungleTemple = 1 << 12,
    SwampHut = 1 << 13,
    Igloo = 1 << 14,
    OceanRuin = 1 << 15,
    BuriedTreasure = 1 << 16,
    Mineshaft = 1 << 17,
    DesertWell = 1 << 18,
    Geode = 1 << 19,
    Fortress = 1 << 20,
    Bastion = 1 << 21,
    EndCity = 1 << 22,
    EndGateway = 1 << 23,
    AbandonedCamp = 1 << 24,
    NetherFossil = 1 << 25,
    Spawn = 1 << 26,
}

impl Feature {
    pub const ALL: [Self; 27] = [
        Self::Village,
        Self::Outpost,
        Self::Shipwreck,
        Self::Monument,
        Self::Mansion,
        Self::AncientCity,
        Self::TrailRuins,
        Self::TrialChambers,
        Self::RuinedPortal,
        Self::Stronghold,
        Self::SlimeChunk,
        Self::DesertPyramid,
        Self::JungleTemple,
        Self::SwampHut,
        Self::Igloo,
        Self::OceanRuin,
        Self::BuriedTreasure,
        Self::Mineshaft,
        Self::DesertWell,
        Self::Geode,
        Self::Fortress,
        Self::Bastion,
        Self::EndCity,
        Self::EndGateway,
        Self::AbandonedCamp,
        Self::NetherFossil,
        Self::Spawn,
    ];

    /// The coarsest map scale, in blocks per pixel, at which the marker stays readable.
    pub fn max_scale(self) -> i32 {
        match self {
            Self::SlimeChunk
            | Self::TrialChambers
            | Self::RuinedPortal
            | Self::OceanRuin
            | Self::Mineshaft
            | Self::Geode
            | Self::EndGateway
            | Self::NetherFossil => 4,
            Self::Outpost | Self::Mansion | Self::Stronghold | Self::Fortress | Self::Spawn => 64,
            _ => 16,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layers(pub(super) u32);

impl Layers {
    pub fn contains(self, feature: Feature) -> bool {
        self.0 & feature as u32 != 0
    }
    pub fn toggle(&mut self, feature: Feature) {
        self.0 ^= feature as u32;
    }
    pub fn set(&mut self, feature: Feature, on: bool) {
        if on {
            self.0 |= feature as u32;
        } else {
            self.0 &= !(feature as u32);
        }
    }
    pub fn count(self) -> u32 {
        self.0.count_ones()
    }
    /// Keeps the selected features whose markers remain readable at scale.
    pub fn at_scale(self, scale: i32) -> Self {
        let visible = Feature::ALL
            .into_iter()
            .filter(|feature| self.contains(*feature) && scale <= feature.max_scale())
            .fold(0, |mask, feature| mask | feature as u32);
        Self(visible)
    }
}
