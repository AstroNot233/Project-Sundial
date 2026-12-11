// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::content_catalog::{
    MatchInputError, ProjectKind, Provider, Query, SearchSort,
};

use super::Mode;

const SORT_OPTIONS: [(Option<SearchSort>, &str); 4] = [
    (None, "discover.sort.automatic"),
    (Some(SearchSort::Downloads), "discover.sort.downloads"),
    (Some(SearchSort::Relevance), "discover.sort.relevance"),
    (Some(SearchSort::Featured), "discover.sort.featured"),
];

pub(super) fn sort_options(
    provider: Provider,
) -> impl Iterator<Item = (Option<SearchSort>, &'static str)> {
    SORT_OPTIONS
        .into_iter()
        .filter(move |(sort, _)| sort.is_none_or(|sort| sort.is_supported_by(provider)))
}

fn automatic_sort(provider: Provider, term: &str) -> SearchSort {
    if term.is_empty() {
        return SearchSort::Downloads;
    }
    match provider {
        Provider::Modrinth | Provider::BbsMc => SearchSort::Relevance,
        Provider::CurseForge => SearchSort::Featured,
    }
}

pub(super) fn query_for(
    provider: Provider,
    mode: Mode,
    value: &str,
    kind: Option<ProjectKind>,
    sort: Option<SearchSort>,
) -> Result<Query, &'static str> {
    let value = value.trim();
    match mode {
        Mode::Search => Ok(Query::Search {
            target: None,
            term: value.to_owned(),
            kind,
            sort: Some(sort.unwrap_or_else(|| automatic_sort(provider, value))),
            cursor: None,
        }),
        Mode::Project if value.is_empty() => Err("discover.enter-project"),
        Mode::Project => Ok(Query::Project {
            key: value.to_owned(),
            kind,
        }),
        Mode::Match => Query::match_file(provider, value).map_err(|error| match error {
            MatchInputError::Sha1 => "discover.invalid-sha1",
            MatchInputError::Fingerprint => "discover.invalid-fingerprint",
            MatchInputError::Unsupported => "discover.match-unavailable",
        }),
    }
}
