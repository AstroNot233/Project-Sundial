// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::{Channel, Sha1, Target};
use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshen {
    Expired,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionRecord {
    pub reference: VersionRef,
    pub project: ProjectRef,
    pub label: String,
    pub channel: Channel,
    pub published_at: i64,
    pub primary_sha1: Option<Sha1>,
    pub file_name: Option<String>,
    pub loaders: Vec<String>,
    pub game_versions: Vec<String>,
    pub dependencies: Vec<Dependency>,
    /// Every downloadable file the catalog lists for this version.
    pub files: Vec<FileRecord>,
}

/// One downloadable file of a catalog version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecord {
    pub sha1: Sha1,
    /// Modrinth publishes SHA-512; CurseForge does not.
    pub sha512: Option<String>,
    /// Absent when the catalog withholds the download.
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub project: Option<ProjectRef>,
    pub version: Option<VersionRef>,
    pub kind: DependencyKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DependencyKind {
    Required = 1,
    Optional = 2,
    Incompatible = 3,
    Embedded = 4,
}

impl DependencyKind {
    pub(super) fn stored(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Required),
            2 => Some(Self::Optional),
            3 => Some(Self::Incompatible),
            4 => Some(Self::Embedded),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRecord {
    pub reference: ProjectRef,
    pub slug: String,
    pub name: String,
    pub authors: Vec<String>,
    pub icon_url: Option<String>,
    pub latest: Option<VersionRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    pub sha1: Sha1,
    pub platform: Platform,
    pub version: Option<VersionRef>,
}

/// The cached identity needed to plan an update or replace an installed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledMatch {
    pub platform: Platform,
    pub reference: VersionRef,
    pub project: ProjectRef,
    pub channel: Channel,
    pub file_name: Option<String>,
}

/// One provider's cached catalog version for a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogMatch {
    pub project: ProjectRef,
    pub version: VersionRef,
    /// The version's file with the looked-up digest, when the catalog listed it.
    pub file: Option<FileRecord>,
}

/// Every provider's cached catalog version for one file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderMatches {
    pub modrinth: Option<CatalogMatch>,
    pub curseforge: Option<CatalogMatch>,
}

/// Cached compatibility results for a game target, including older releases.
#[derive(Default)]
pub struct UpgradeVersions {
    pub installed: Option<VersionRecord>,
    pub candidate: Option<VersionRecord>,
    pub checked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct UpdateKey {
    pub project: ProjectRef,
    pub target: Target,
    pub installed_sha1: Option<Sha1>,
}

impl UpdateKey {
    pub fn new(project: ProjectRef, target: Target, installed_sha1: &Sha1) -> Self {
        let installed_sha1 =
            (project.platform() == Some(Platform::Modrinth)).then(|| installed_sha1.clone());
        Self {
            project,
            target,
            installed_sha1,
        }
    }

    pub(crate) fn hash_key(&self) -> &str {
        self.installed_sha1.as_ref().map_or("", Sha1::as_str)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRecord {
    pub key: UpdateKey,
    pub latest: Option<VersionRef>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Description {
    pub identities: Vec<ProjectRef>,
    pub platform: Option<Platform>,
    pub unmatched: bool,
    pub modrinth_lookup_needed: bool,
    pub curseforge_lookup_needed: bool,
    pub installed: Option<VersionRecord>,
    pub project: Option<ProjectRecord>,
    pub project_stale: bool,
    pub latest: Option<VersionRecord>,
    pub update_checked: bool,
    pub update_stale: bool,
    pub update: Option<VersionRecord>,
}

impl Description {
    /// Expiration and missing provider responses both warrant a normal refresh.
    pub fn needs_refresh(&self, curseforge_configured: bool, check_updates: bool) -> bool {
        self.modrinth_lookup_needed
            || (curseforge_configured && self.curseforge_lookup_needed)
            || self.platform.is_some_and(|platform| {
                (platform == Platform::Modrinth || curseforge_configured)
                    && (self.project.is_none()
                        || self.project_stale
                        || (check_updates && (!self.update_checked || self.update_stale)))
            })
    }
}
