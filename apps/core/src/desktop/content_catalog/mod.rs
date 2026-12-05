// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop browsing and file identification across the remote content catalogs.

use std::time::Duration;
use url::Url;

use super::data::DataRoot;
use super::on_worker;

mod curseforge;
pub mod desktop_service;
mod download;
pub mod images;
mod kind;
mod modrinth;

pub use download::{CatalogDownloadError, VersionFile};
pub use kind::ProjectKind;

const PAGE_SIZE: u8 = 16;
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Modrinth,
    CurseForge,
}

#[derive(Clone)]
pub enum Query {
    Search {
        target: Option<SearchTarget>,
        term: String,
        kind: Option<ProjectKind>,
        sort: Option<SearchSort>,
        cursor: Option<PageCursor>,
    },
    Project {
        key: String,
        kind: Option<ProjectKind>,
    },
    Versions {
        project_id: String,
        cursor: Option<PageCursor>,
    },
    Match {
        value: String,
    },
}

/// The game and compatible loaders used to scope a catalog search to an instance.
#[derive(Clone)]
pub struct SearchTarget(axlauncher_content_index::Target);

impl SearchTarget {
    pub(in crate::desktop) fn from_instance(target: axlauncher_content_index::Target) -> Self {
        Self(target)
    }

    fn minecraft(&self) -> &str {
        self.0.minecraft()
    }
    fn loaders(&self) -> &[String] {
        self.0.loaders()
    }
    fn curseforge_loaders(&self) -> Vec<super::curseforge::ModLoaderType> {
        axlauncher_instance_content::targets::curseforge(&self.0)
    }
}

/// Explicit ordering for a search. Omit it to sort by downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchSort {
    Relevance,
    Featured,
    Downloads,
}

impl SearchSort {
    /// Download count is available in both catalogs.
    pub fn is_supported_by(self, provider: Provider) -> bool {
        matches!(
            (self, provider),
            (Self::Downloads, _)
                | (Self::Relevance, Provider::Modrinth)
                | (Self::Featured, Provider::CurseForge)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchInputError {
    Sha1,
    Fingerprint,
}

impl Query {
    /// Validates the provider's file identifier before starting a lookup.
    pub fn match_file(provider: Provider, value: &str) -> Result<Self, MatchInputError> {
        match provider {
            Provider::Modrinth if !super::modrinth::HashAlgorithm::Sha1.accepts(value) => {
                return Err(MatchInputError::Sha1);
            }
            Provider::CurseForge if value.parse::<u32>().is_err() => {
                return Err(MatchInputError::Fingerprint);
            }
            _ => {}
        }
        Ok(Self::Match {
            value: value.to_owned(),
        })
    }
}

#[derive(Clone, Copy)]
pub struct PageCursor(Cursor);

#[derive(Clone, Copy)]
enum Cursor {
    Modrinth(u32),
    CurseForge(super::curseforge::PageRequest),
}

pub enum Lookup {
    Search(Page<ProjectSummary>),
    Project(Box<ProjectDetails>),
    Versions(Page<VersionSummary>),
    Matches(Vec<VersionSummary>),
}

#[non_exhaustive]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<PageCursor>,
}

#[non_exhaustive]
pub struct ProjectSummary {
    pub id: String,
    pub slug: Option<String>,
    pub name: String,
    pub summary: String,
    pub icon_url: Option<String>,
    pub kinds: Vec<ProjectKind>,
}

#[non_exhaustive]
pub struct ProjectDetails {
    pub project: ProjectSummary,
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

#[non_exhaustive]
pub struct VersionSummary {
    pub id: String,
    pub project_id: String,
    pub number: String,
    pub date: Option<String>,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub files: Vec<VersionFile>,
}

pub(super) fn read_lookup(
    paths: Option<DataRoot>,
    provider: Provider,
    query: Query,
    cancelled: impl Future<Output = ()>,
) -> Result<Lookup, String> {
    on_worker(async {
        let request = read_provider(paths.as_ref(), provider, query);
        tokio::select! {
            biased;
            () = cancelled => Err("Lookup cancelled.".into()),
            result = tokio::time::timeout(LOOKUP_TIMEOUT, request) => {
                result.map_err(|_| "The catalog lookup timed out.".to_owned())?
            }
        }
    })
    .map_err(|error| error.to_string())?
}

async fn read_provider(
    paths: Option<&DataRoot>,
    provider: Provider,
    query: Query,
) -> Result<Lookup, String> {
    match provider {
        Provider::Modrinth => modrinth::query(paths.map(|paths| &paths.0), query).await,
        Provider::CurseForge => curseforge::query(query).await,
    }
}
