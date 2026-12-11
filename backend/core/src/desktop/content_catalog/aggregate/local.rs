// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{cmp::Reverse, collections::BTreeMap};

use axlauncher_content_names::NameIndex;
use futures::future::join_all;

use super::{ProjectSummary, Provider, SearchRequest, SourceFetch, names, within_source_timeout};

const MAX_LOCAL_PROJECTS: usize = 100;

pub(super) async fn rank(
    request: &SearchRequest,
    names: Option<&NameIndex>,
    providers: &[Provider],
    fetch: &impl SourceFetch,
) -> Vec<ProjectSummary> {
    let Some(names) = names else {
        return Vec::new();
    };
    let hits: BTreeMap<_, _> = names
        .search(&request.term, None)
        .into_iter()
        .filter_map(|hit| {
            let provider = Provider::from(hit.project().platform()?);
            providers
                .contains(&provider)
                .then(|| ((provider, hit.project().id().to_owned()), hit.tier()))
        })
        .take(MAX_LOCAL_PROJECTS)
        .collect();
    let batches = providers.iter().copied().filter_map(|provider| {
        let ids: Vec<_> = hits
            .keys()
            .filter(|(source, _)| *source == provider)
            .map(|(_, id)| id.clone())
            .collect();
        (!ids.is_empty()).then(|| fetch_batch(fetch, provider, ids, request))
    });
    let mut projects: Vec<_> = join_all(batches)
        .await
        .into_iter()
        .flatten()
        .filter_map(|mut project| {
            let &tier = hits.get(&(project.source, project.id.clone()))?;
            names::describe_project(names, &mut project);
            Some((tier, project))
        })
        .collect();
    projects.sort_by(|(left_tier, left), (right_tier, right)| {
        (left_tier, Reverse(left.downloads), &left.id, left.source).cmp(&(
            right_tier,
            Reverse(right.downloads),
            &right.id,
            right.source,
        ))
    });
    projects.into_iter().map(|(_, project)| project).collect()
}

async fn fetch_batch(
    fetch: &impl SourceFetch,
    provider: Provider,
    ids: Vec<String>,
    request: &SearchRequest,
) -> Vec<ProjectSummary> {
    within_source_timeout(fetch.local(provider, ids, request)).await.unwrap_or_else(|error| {
        tracing::debug!(?provider, %error, "could not read catalog metadata for local name matches");
        Vec::new()
    })
}
