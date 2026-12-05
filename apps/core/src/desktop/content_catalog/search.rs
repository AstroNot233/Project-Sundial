// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, future::Future, sync::Arc};

use axlauncher_content_names::{Hit, NameIndex, Tier};
use axlauncher_domain::content::{Platform, ProjectRef};

use super::{Lookup, Page, PageCursor, ProjectSummary, Provider, SearchSort};

const MAX_LOCAL_PROJECTS: usize = 100;

pub(super) struct LocalProject {
    pub summary: ProjectSummary,
    pub downloads: u64,
    pub featured: bool,
}

pub(super) async fn merge<F, R, L, LF, E>(
    provider: Provider,
    term: String,
    sort: Option<SearchSort>,
    cursor: Option<PageCursor>,
    remote: F,
    local: L,
) -> Result<Lookup, String>
where
    F: FnOnce(String, Option<PageCursor>) -> R,
    R: Future<Output = Result<Page<ProjectSummary>, E>>,
    L: FnOnce(Vec<String>) -> LF,
    LF: Future<Output = Result<Vec<LocalProject>, E>>,
    E: std::fmt::Display,
{
    let names = NameIndex::embedded().map_err(|error| error.to_string())?;
    merge_with(names, provider, term, sort, cursor, remote, local).await
}

async fn merge_with<F, R, L, LF, E>(
    names: &NameIndex<'_>,
    provider: Provider,
    term: String,
    sort: Option<SearchSort>,
    cursor: Option<PageCursor>,
    remote: F,
    local: L,
) -> Result<Lookup, String>
where
    F: FnOnce(String, Option<PageCursor>) -> R,
    R: Future<Output = Result<Page<ProjectSummary>, E>>,
    L: FnOnce(Vec<String>) -> LF,
    LF: Future<Output = Result<Vec<LocalProject>, E>>,
    E: std::fmt::Display,
{
    let platform = platform(provider);
    let first_page = cursor.is_none();
    let mut excluded = cursor
        .as_ref()
        .and_then(PageCursor::local_ids)
        .map_or_else(BTreeSet::new, |ids| (**ids).clone());
    let rewritten = names.rewrite(&term);
    let mut hits = if first_page {
        names.search(&term, Some(platform))
    } else {
        Vec::new()
    };
    hits.truncate(MAX_LOCAL_PROJECTS);
    let ids: Vec<_> = hits
        .iter()
        .map(|hit| hit.project().id().to_owned())
        .collect::<Vec<_>>();
    let local = async {
        if ids.is_empty() {
            Ok(Vec::new())
        } else {
            local(ids).await
        }
    };
    let (mut local, mut remote) = fetch_pages(local, remote(rewritten, cursor)).await?;
    for project in &mut local {
        describe_project(names, platform, &mut project.summary);
        excluded.insert(project.summary.id.clone());
    }
    local.sort_by(|left, right| compare_local(&hits, sort, left, right));
    for project in &mut remote.items {
        describe_project(names, platform, project);
    }
    remote
        .items
        .retain(|project| excluded.insert(project.id.clone()));
    let mut items = local
        .into_iter()
        .map(|project| project.summary)
        .collect::<Vec<_>>();
    items.append(&mut remote.items);
    if let Some(cursor) = remote.next.take() {
        remote.next = Some(cursor.with_local_ids(Some(Arc::new(excluded))));
    }
    Ok(Lookup::Search(Page {
        items,
        next: remote.next,
    }))
}

async fn fetch_pages<LF, RF, E>(
    local: LF,
    remote: RF,
) -> Result<(Vec<LocalProject>, Page<ProjectSummary>), String>
where
    LF: Future<Output = Result<Vec<LocalProject>, E>>,
    RF: Future<Output = Result<Page<ProjectSummary>, E>>,
    E: std::fmt::Display,
{
    let (local, remote) = tokio::join!(local, remote);
    let local = local.unwrap_or_else(|error| {
        tracing::debug!(%error, "could not read catalog metadata for local name matches");
        Vec::new()
    });
    match remote {
        Ok(page) => Ok((local, page)),
        Err(error) if local.is_empty() => Err(error.to_string()),
        Err(error) => {
            tracing::debug!(%error, "could not search the remote catalog");
            Ok((
                local,
                Page {
                    items: Vec::new(),
                    next: None,
                },
            ))
        }
    }
}

fn compare_local(
    hits: &[Hit<'_>],
    sort: Option<SearchSort>,
    left: &LocalProject,
    right: &LocalProject,
) -> std::cmp::Ordering {
    let tier = tier_rank(hits, &left.summary).cmp(&tier_rank(hits, &right.summary));
    let popularity = match sort.unwrap_or(SearchSort::Downloads) {
        SearchSort::Downloads => right.downloads.cmp(&left.downloads),
        SearchSort::Featured => right.featured.cmp(&left.featured),
        SearchSort::Relevance => std::cmp::Ordering::Equal,
    };
    tier.then(popularity)
        .then_with(|| left.summary.id.cmp(&right.summary.id))
}

pub(super) fn describe(provider: Provider, result: &mut Lookup) {
    let Ok(names) = NameIndex::embedded() else {
        return;
    };
    let platform = platform(provider);
    match result {
        Lookup::Search(page) => page
            .items
            .iter_mut()
            .for_each(|item| describe_project(names, platform, item)),
        Lookup::Project(details) => describe_project(names, platform, &mut details.project),
        Lookup::Versions(_) | Lookup::Matches(_) => {}
    }
}

fn tier_rank(hits: &[Hit<'_>], project: &ProjectSummary) -> Tier {
    hits.iter()
        .find(|hit| hit.project().id() == project.id)
        .map_or(Tier::Contains, |hit| hit.tier())
}

fn describe_project(names: &NameIndex<'_>, platform: Platform, project: &mut ProjectSummary) {
    let Some(reference) = ProjectRef::parse(&format!("{platform}:{}", project.id)) else {
        return;
    };
    if let Some(bilingual) = names.names(&reference) {
        project.name_zh = bilingual.zh().map(str::to_owned);
        project.name_en = bilingual.en().map(str::to_owned);
    }
}

fn platform(provider: Provider) -> Platform {
    match provider {
        Provider::Modrinth => Platform::Modrinth,
        Provider::CurseForge => Platform::CurseForge,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/content_catalog/search.rs"]
mod tests;
