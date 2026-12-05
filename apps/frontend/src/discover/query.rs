// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::content_catalog::{
    MatchInputError, ProjectKind, Provider, Query, SearchSort,
};

use super::Mode;

const SORT_OPTIONS: [(SearchSort, &str); 3] = [
    (SearchSort::Downloads, "discover.sort.downloads"),
    (SearchSort::Relevance, "discover.sort.relevance"),
    (SearchSort::Featured, "discover.sort.featured"),
];

pub(super) fn sort_options(provider: Provider) -> impl Iterator<Item = (SearchSort, &'static str)> {
    SORT_OPTIONS
        .into_iter()
        .filter(move |(sort, _)| sort.is_supported_by(provider))
}

pub(super) fn query_for(
    provider: Provider,
    mode: Mode,
    value: &str,
    kind: Option<ProjectKind>,
    sort: SearchSort,
) -> Result<Query, &'static str> {
    match mode {
        Mode::Search => Ok(Query::Search {
            target: None,
            term: value.to_owned(),
            kind,
            sort: Some(sort),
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
        }),
    }
}
