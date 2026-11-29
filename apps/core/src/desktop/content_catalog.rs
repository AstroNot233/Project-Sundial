// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop browsing and file identification across the remote content catalogs.

use std::time::Duration;

use axlauncher_storage::DataDir;
use url::Url;

use super::on_worker;

#[path = "content_catalog/curseforge.rs"]
mod curseforge;
#[path = "content_catalog/download.rs"]
mod download;
#[path = "content_catalog/kind.rs"]
mod kind;
#[path = "content_catalog/modrinth.rs"]
mod modrinth;

pub use download::VersionFile;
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

/// Catalog requests run off the UI thread and release their work on cancellation.
pub fn lookup(
    paths: Option<&DataDir>,
    provider: Provider,
    query: Query,
    cancelled: impl Future<Output = ()>,
) -> Result<Lookup, String> {
    on_worker(async {
        let request = async {
            match provider {
                Provider::Modrinth => modrinth::query(paths, query).await,
                Provider::CurseForge => curseforge::query(query).await,
            }
        };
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
