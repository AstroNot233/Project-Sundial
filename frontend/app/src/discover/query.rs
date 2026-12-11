// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::content_catalog::{
    MatchInputError, ProjectKind, Query, SearchOrder, SearchScope,
};

use super::Mode;

pub(super) fn sort_options() -> impl Iterator<Item = (SearchOrder, &'static str)> {
    [
        (SearchOrder::Automatic, "discover.sort.automatic"),
        (SearchOrder::Downloads, "discover.sort.downloads"),
    ]
    .into_iter()
}

pub(super) fn query_for(
    scope: SearchScope,
    mode: Mode,
    value: &str,
    kind: ProjectKind,
    order: SearchOrder,
) -> Result<Query, &'static str> {
    let value = value.trim();
    match mode {
        Mode::Search => Ok(Query::Search {
            scope,
            target: None,
            term: value.to_owned(),
            kind,
            order,
            cursor: None,
        }),
        Mode::Project => {
            let SearchScope::Only(provider) = scope else {
                return Err("discover.project-source-required");
            };
            if value.is_empty() {
                return Err("discover.enter-project");
            }
            Ok(Query::Project {
                provider,
                key: value.to_owned(),
                kind: Some(kind),
            })
        }
        Mode::Match => Query::match_file(scope, value).map_err(|error| match error {
            MatchInputError::Sha1 => "discover.invalid-sha1",
            MatchInputError::Fingerprint => "discover.invalid-fingerprint",
            MatchInputError::Unsupported => "discover.match-unavailable",
            MatchInputError::Unrecognized => "discover.invalid-match",
        }),
    }
}
