// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use url::Url;

use super::{
    ExternalDownload, ProjectKind, Provider, VersionFile,
    identity::{HashCandidates, PairMap, SourceRef},
};

mod cursor;
mod fusion;

pub use cursor::PageCursor;
pub(super) use cursor::{Cursor, Pending, SearchCursor};
pub(super) use fusion::Take;

pub(super) struct SourceWindow {
    pub items: Vec<ProjectSummary>,
    pub next: Option<Cursor>,
    pub sha1: HashCandidates,
}

#[non_exhaustive]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<PageCursor>,
}

#[non_exhaustive]
#[derive(Clone)]
pub struct ProjectSummary {
    pub source: Provider,
    pub counterpart: Option<(Provider, String)>,
    pub id: String,
    pub slug: Option<String>,
    pub name: String,
    pub summary: String,
    pub icon_url: Option<String>,
    pub kinds: Vec<ProjectKind>,
    pub name_zh: Option<String>,
    pub name_en: Option<String>,
    /// Lifetime downloads as reported by the catalog.
    pub downloads: Option<u64>,
    /// When the project last changed, as an RFC 3339 timestamp.
    pub updated: Option<String>,
    /// Catalog categories: Modrinth slugs or CurseForge display names.
    pub categories: Vec<String>,
}

impl ProjectSummary {
    pub(super) fn source_ref(&self) -> SourceRef {
        SourceRef(self.source, self.id.clone())
    }

    pub(super) fn identify(&mut self, pairs: &PairMap) {
        self.counterpart = pairs
            .counterpart(&self.source_ref())
            .map(|other| (other.0, other.1.clone()));
    }
}

#[non_exhaustive]
pub struct ProjectDetails {
    pub project: ProjectSummary,
    pub counterpart: Option<ProjectSummary>,
    pub description: Result<Description, String>,
    pub versions: Result<Page<VersionSummary>, String>,
}

#[non_exhaustive]
pub struct Description {
    pub source: String,
    pub format: DescriptionFormat,
    pub base_url: Option<Url>,
}

#[derive(Clone, Copy)]
pub enum DescriptionFormat {
    Markdown,
    Html,
}

/// The channel published by a catalog for a version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseChannel {
    Release,
    Beta,
    Alpha,
}

impl From<axlauncher_spi::modrinth::VersionType> for ReleaseChannel {
    fn from(channel: axlauncher_spi::modrinth::VersionType) -> Self {
        use axlauncher_spi::modrinth::VersionType;
        match channel {
            VersionType::Release => Self::Release,
            VersionType::Beta => Self::Beta,
            VersionType::Alpha => Self::Alpha,
        }
    }
}

#[non_exhaustive]
#[derive(Clone)]
pub struct VersionSummary {
    pub id: String,
    pub project_id: String,
    pub number: String,
    pub date: Option<String>,
    pub channel: Option<ReleaseChannel>,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub files: Vec<VersionFile>,
    pub(in crate::desktop) external_downloads: Vec<ExternalDownload>,
}

impl VersionSummary {
    /// Links that let the browser download an archive for the selected version.
    pub fn external_downloads(&self) -> &[ExternalDownload] {
        &self.external_downloads
    }
}
