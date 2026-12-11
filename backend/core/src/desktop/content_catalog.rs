// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop browsing and file identification across the remote content catalogs.

use axlauncher_content_names::NameIndex;
use std::{collections::BTreeSet, sync::Arc, time::Duration};
use url::Url;

use super::data::DataRoot;
use super::on_current_runtime;

mod bbsmc;
mod curseforge;
pub mod desktop_service;
mod download;
pub mod images;
mod kind;
mod modrinth;
mod modrinth_batches;
pub mod modrinth_service;
mod search;

pub use axlauncher_content_catalog::bbsmc::{DownloadSite, ExternalDownload};
pub use download::{CatalogDownloadError, VersionFile};
pub use kind::ProjectKind;

const PAGE_SIZE: u8 = 16;
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Modrinth,
    CurseForge,
    BbsMc,
}

impl Provider {
    /// Only providers that support instance content have an installed platform identity.
    pub fn platform(self) -> Option<axlauncher_domain::content::Platform> {
        use axlauncher_domain::content::Platform;
        match self {
            Self::Modrinth => Some(Platform::Modrinth),
            Self::CurseForge => Some(Platform::CurseForge),
            Self::BbsMc => None,
        }
    }
}

impl From<axlauncher_domain::content::Platform> for Provider {
    fn from(platform: axlauncher_domain::content::Platform) -> Self {
        match platform {
            axlauncher_domain::content::Platform::Modrinth => Self::Modrinth,
            axlauncher_domain::content::Platform::CurseForge => Self::CurseForge,
        }
    }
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

    pub fn minecraft(&self) -> &str {
        self.0.minecraft()
    }
    pub fn loaders(&self) -> &[String] {
        self.0.loaders()
    }
    fn curseforge_loaders(&self) -> Vec<super::curseforge::ModLoaderType> {
        axlauncher_instance_content::targets::curseforge(&self.0)
    }
}

/// One bounded project suggestion from the bundled multilingual index.
pub struct LocalSuggestion {
    pub name: String,
    pub project_id: String,
}

/// Local name and abbreviation suggestions for one provider.
pub(super) fn suggestions(
    paths: Option<&DataRoot>,
    term: &str,
    provider: Provider,
    limit: usize,
) -> Vec<LocalSuggestion> {
    if term.trim().is_empty() || term.len() > 512 {
        return Vec::new();
    }
    let Some(platform) = provider.platform() else {
        return Vec::new();
    };
    let Some(names) = cached_names(paths) else {
        return Vec::new();
    };
    names
        .suggest(term, Some(platform), limit)
        .into_iter()
        .map(|hit| LocalSuggestion {
            name: hit
                .names()
                .en()
                .or(hit.names().zh())
                .unwrap_or(hit.project().id())
                .to_owned(),
            project_id: hit.project().id().to_owned(),
        })
        .collect()
}

fn cached_names(paths: Option<&DataRoot>) -> Option<Arc<NameIndex>> {
    paths?;
    match axlauncher_content_names::embedded() {
        Ok(names) => Some(names),
        Err(error) => {
            tracing::warn!(%error, "could not load catalog names");
            None
        }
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
    /// Download count is available in every catalog.
    pub fn is_supported_by(self, provider: Provider) -> bool {
        matches!(
            (self, provider),
            (Self::Downloads, _)
                | (Self::Relevance, Provider::Modrinth | Provider::BbsMc)
                | (Self::Featured, Provider::CurseForge)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchInputError {
    Sha1,
    Fingerprint,
    Unsupported,
}

impl Query {
    /// Validates the provider's file identifier before starting a lookup.
    pub fn match_file(provider: Provider, value: &str) -> Result<Self, MatchInputError> {
        match provider {
            Provider::BbsMc => return Err(MatchInputError::Unsupported),
            Provider::Modrinth if !axlauncher_spi::modrinth::HashAlgorithm::Sha1.accepts(value) => {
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

#[derive(Clone)]
pub struct PageCursor(Cursor, Option<Arc<BTreeSet<String>>>);

impl PageCursor {
    fn new(cursor: Cursor) -> Self {
        Self(cursor, None)
    }

    fn provider_cursor(&self) -> Cursor {
        self.0
    }

    fn local_ids(&self) -> Option<&Arc<BTreeSet<String>>> {
        self.1.as_ref()
    }

    fn with_local_ids(self, ids: Option<Arc<BTreeSet<String>>>) -> Self {
        Self(self.0, ids)
    }
}

#[derive(Clone, Copy)]
enum Cursor {
    Modrinth(u32),
    CurseForge(super::curseforge::PageRequest),
    BbsMc(u32),
}

pub enum Lookup {
    Search {
        page: Page<ProjectSummary>,
        remote_incomplete: bool,
    },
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
#[derive(Clone)]
pub struct ProjectSummary {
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
    pub(super) external_downloads: Vec<ExternalDownload>,
}

impl VersionSummary {
    /// Links that let the browser download an archive for the selected version.
    pub fn external_downloads(&self) -> &[ExternalDownload] {
        &self.external_downloads
    }
}

pub(super) fn read_lookup(
    paths: Option<DataRoot>,
    provider: Provider,
    query: Query,
    cancelled: impl Future<Output = ()>,
) -> Result<Lookup, String> {
    on_current_runtime(async {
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

pub(super) async fn read_provider(
    paths: Option<&DataRoot>,
    provider: Provider,
    query: Query,
) -> Result<Lookup, String> {
    let names = provider.platform().and_then(|_| cached_names(paths));
    let empty = NameIndex::default();
    let names = names.as_deref().unwrap_or(&empty);
    let mut result = match provider {
        Provider::Modrinth => modrinth::query(paths.map(|paths| &paths.0), names, query).await,
        Provider::CurseForge => curseforge::query(names, query).await,
        Provider::BbsMc => return bbsmc::query(query).await,
    }?;
    search::describe(names, provider, &mut result);
    Ok(result)
}
