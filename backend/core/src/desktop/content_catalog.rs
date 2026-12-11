// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop browsing and file identification across the remote content catalogs.

use std::time::Duration;

use super::data::DataRoot;
use super::on_current_runtime;

mod aggregate;
mod bbsmc;
mod curseforge;
pub mod desktop_service;
mod download;
pub(in crate::desktop) mod equivalences;
mod identity;
pub mod images;
mod kind;
mod model;
mod modrinth;
mod modrinth_batches;
pub mod modrinth_service;
mod names;
mod sources;

use aggregate::SearchRequest;
pub use axlauncher_content_catalog::bbsmc::{DownloadSite, ExternalDownload};
pub use download::{CatalogDownloadError, VersionFile};
pub use kind::ProjectKind;
use model::Cursor;
pub use model::PageCursor;
pub use model::{
    Description, DescriptionFormat, Page, ProjectDetails, ProjectSummary, ReleaseChannel,
    VersionSummary,
};
pub use names::LocalSuggestion;
pub(super) use names::suggestions;
pub use sources::{SkipReason, SourceStatus};

const PAGE_SIZE: u8 = 16;
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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
        scope: SearchScope,
        target: Option<SearchTarget>,
        term: String,
        kind: ProjectKind,
        order: SearchOrder,
        cursor: Option<PageCursor>,
    },
    Project {
        provider: Provider,
        key: String,
        kind: Option<ProjectKind>,
    },
    Versions {
        provider: Provider,
        project_id: String,
        cursor: Option<PageCursor>,
    },
    Match {
        provider: Provider,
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

/// The catalogs selected for a discovery search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchScope {
    All,
    Only(Provider),
}

impl SearchScope {
    pub(super) fn includes(self, provider: Provider) -> bool {
        match self {
            Self::All => true,
            Self::Only(selected) => selected == provider,
        }
    }
}

/// Ranking for discovery results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchOrder {
    Automatic,
    Downloads,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchInputError {
    Sha1,
    Fingerprint,
    Unsupported,
    Unrecognized,
}

impl Query {
    /// Validates the provider's file identifier before starting a lookup.
    pub fn match_file(scope: SearchScope, value: &str) -> Result<Self, MatchInputError> {
        let sha1 = axlauncher_spi::modrinth::HashAlgorithm::Sha1.accepts(value);
        let fingerprint = value.parse::<u32>().is_ok();
        let provider = match scope {
            SearchScope::Only(provider) => provider,
            SearchScope::All if sha1 => Provider::Modrinth,
            SearchScope::All if fingerprint => Provider::CurseForge,
            SearchScope::All => return Err(MatchInputError::Unrecognized),
        };
        match provider {
            Provider::BbsMc => return Err(MatchInputError::Unsupported),
            Provider::Modrinth if !sha1 => {
                return Err(MatchInputError::Sha1);
            }
            Provider::CurseForge if !fingerprint => {
                return Err(MatchInputError::Fingerprint);
            }
            _ => {}
        }
        Ok(Self::Match {
            provider,
            value: value.to_owned(),
        })
    }
}

pub enum Lookup {
    Search {
        page: Page<ProjectSummary>,
        sources: Vec<(Provider, SourceStatus)>,
    },
    Project(Box<ProjectDetails>),
    Versions(Page<VersionSummary>),
    Matches(Vec<VersionSummary>),
}

pub(super) fn read_lookup(
    paths: Option<DataRoot>,
    query: Query,
    cancelled: impl Future<Output = ()>,
) -> Result<Lookup, String> {
    on_current_runtime(async {
        let request = read(paths.as_ref(), query);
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

pub(super) async fn read(paths: Option<&DataRoot>, query: Query) -> Result<Lookup, String> {
    let provider = match query {
        Query::Search {
            scope,
            target,
            term,
            kind,
            order,
            cursor,
        } => {
            let request = SearchRequest {
                scope,
                target,
                term,
                kind,
                order,
            };
            return aggregate::search(request, cursor, paths).await;
        }
        Query::Project { provider, .. }
        | Query::Versions { provider, .. }
        | Query::Match { provider, .. } => provider,
    };
    let names = matches!(query, Query::Project { .. })
        .then(|| names::cached_names(paths))
        .flatten();
    let pairs = if matches!(query, Query::Project { .. }) && provider.platform().is_some() {
        let (paths, names) = (paths.cloned(), names.clone());
        tokio::task::spawn_blocking(move || {
            identity::PairMap::load(paths.as_ref(), names.as_deref())
        })
        .await
        .map_err(|error| error.to_string())?
    } else {
        identity::PairMap::default()
    };
    let mut result = match provider {
        Provider::Modrinth => modrinth::query(paths.map(|paths| &paths.0), &pairs, query).await,
        Provider::CurseForge => curseforge::query(&pairs, query).await,
        Provider::BbsMc => bbsmc::query(query).await,
    }?;
    if let Lookup::Project(details) = &mut result
        && let Some(names) = names
    {
        names::describe_project(&names, &mut details.project);
        if let Some(counterpart) = &mut details.counterpart {
            names::describe_project(&names, counterpart);
        }
    }
    Ok(result)
}

async fn lookup_summary(provider: Provider, id: &str) -> Result<ProjectSummary, String> {
    match provider {
        Provider::Modrinth => modrinth::summary(id)
            .await
            .map_err(|error| error.to_string()),
        Provider::CurseForge => curseforge::summary(id)
            .await
            .map_err(|error| error.to_string()),
        Provider::BbsMc => Err("BBSMC has no counterpart.".into()),
    }
}
