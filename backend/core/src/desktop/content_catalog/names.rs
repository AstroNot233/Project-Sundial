// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, sync::Arc};

use axlauncher_content_names::NameIndex;

use super::{
    DataRoot, ProjectSummary, Provider, SearchScope,
    identity::{PairMap, SourceRef},
};

/// One bounded project suggestion from the bundled multilingual index.
pub struct LocalSuggestion {
    pub name: String,
    pub project_id: String,
    pub provider: Provider,
}

/// Collapses exact counterpart matches within local name suggestions.
pub(in crate::desktop) fn suggestions(
    paths: Option<&DataRoot>,
    term: &str,
    scope: SearchScope,
    limit: usize,
) -> Vec<LocalSuggestion> {
    if term.trim().is_empty() || term.len() > 512 {
        return Vec::new();
    }
    let platform = match scope {
        SearchScope::All => None,
        SearchScope::Only(provider) => match provider.platform() {
            Some(platform) => Some(platform),
            None => return Vec::new(),
        },
    };
    let Some(names) = cached_names(paths) else {
        return Vec::new();
    };
    let all = scope == SearchScope::All;
    let pairs = if all {
        PairMap::load(paths, Some(&names))
    } else {
        PairMap::default()
    };
    let mut seen = BTreeSet::new();
    names
        .suggest(term, platform, if all { usize::MAX } else { limit })
        .into_iter()
        .filter_map(|hit| {
            let provider = Provider::from(hit.project().platform()?);
            let id = hit.project().id();
            if !seen.insert(pairs.identity(&SourceRef(provider, id.to_owned())).clone()) {
                return None;
            }
            Some(LocalSuggestion {
                provider,
                name: hit
                    .names()
                    .en()
                    .or(hit.names().zh())
                    .unwrap_or(id)
                    .to_owned(),
                project_id: id.to_owned(),
            })
        })
        .take(limit)
        .collect()
}

pub(super) fn cached_names(paths: Option<&DataRoot>) -> Option<Arc<NameIndex>> {
    paths?;
    match axlauncher_content_names::embedded() {
        Ok(names) => Some(names),
        Err(error) => {
            tracing::warn!(%error, "could not load catalog names");
            None
        }
    }
}

pub(super) fn describe_project(names: &NameIndex, project: &mut ProjectSummary) {
    let Some(reference) = project.source_ref().project_ref() else {
        return;
    };
    if let Some(bilingual) = names.names(&reference) {
        project.name_zh = bilingual.zh().map(str::to_owned);
        project.name_en = bilingual.en().map(str::to_owned);
    }
}
