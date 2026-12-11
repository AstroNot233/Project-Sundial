// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Content types supported by the desktop catalog.

use super::Provider;
use axlauncher_domain::ResourceKind;

/// A kind of downloadable Minecraft project in a content catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectKind {
    Mod,
    Modpack,
    ResourcePack,
    Shader,
    DataPack,
    Plugin,
    World,
    Customization,
    AddOn,
}

const KINDS: [ProjectKind; 9] = [
    ProjectKind::Mod,
    ProjectKind::Modpack,
    ProjectKind::ResourcePack,
    ProjectKind::Shader,
    ProjectKind::DataPack,
    ProjectKind::Plugin,
    ProjectKind::World,
    ProjectKind::Customization,
    ProjectKind::AddOn,
];

impl ProjectKind {
    pub fn for_resource(kind: ResourceKind) -> Option<Self> {
        Some(match kind {
            ResourceKind::Mod => Self::Mod,
            ResourceKind::ResourcePack => Self::ResourcePack,
            ResourceKind::ShaderPack => Self::Shader,
            ResourceKind::DataPack => Self::DataPack,
            _ => return None,
        })
    }

    /// The content types that the selected provider can search.
    pub fn for_provider(provider: Provider) -> impl Iterator<Item = Self> {
        KINDS.into_iter().filter(move |kind| match provider {
            Provider::Modrinth => kind.modrinth_type().is_some(),
            Provider::CurseForge => true,
            Provider::BbsMc => *kind == Self::Modpack,
        })
    }

    pub(super) fn modrinth_type(self) -> Option<&'static str> {
        match self {
            Self::Mod => Some("mod"),
            Self::Modpack => Some("modpack"),
            Self::ResourcePack => Some("resourcepack"),
            Self::Shader => Some("shader"),
            Self::DataPack => Some("datapack"),
            Self::Plugin => Some("plugin"),
            Self::World | Self::Customization | Self::AddOn => None,
        }
    }

    pub(in crate::desktop) fn curseforge_class(self) -> u32 {
        match self {
            Self::Mod => 6,
            Self::Modpack => 4471,
            Self::ResourcePack => 12,
            Self::Shader => 6552,
            Self::DataPack => 6945,
            Self::Plugin => 5,
            Self::World => 17,
            Self::Customization => 4546,
            Self::AddOn => 4559,
        }
    }

    pub(super) fn from_modrinth(value: &str) -> Option<Self> {
        KINDS
            .into_iter()
            .find(|kind| kind.modrinth_type() == Some(value))
    }

    pub(super) fn from_curseforge(class: u32) -> Option<Self> {
        KINDS
            .into_iter()
            .find(|kind| kind.curseforge_class() == class)
    }
}
