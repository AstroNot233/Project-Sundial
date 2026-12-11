// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{sync::Arc, time::Duration};

use axlauncher_content_names::NameIndex;
use futures::future::join_all;
use tokio::time::Instant;

use super::{
    Cursor, DataRoot, Lookup, PAGE_SIZE, Page, PageCursor, ProjectKind, ProjectSummary, Provider,
    SearchOrder, SearchScope, SearchTarget,
    identity::{HashCandidates, HashMatches, PairMap, ProjectPair, SourceRef},
    model::{Pending, SearchCursor, SourceWindow, Take},
    names,
    sources::sources_for,
};

mod fetch;
mod hashes;
mod local;

use hashes::{hash_pairs, persist_pairs};

const WINDOW: usize = PAGE_SIZE as usize;
const MAX_WINDOWS_PER_PAGE: usize = 2;
const SOURCE_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) struct SearchRequest {
    pub scope: SearchScope,
    pub target: Option<SearchTarget>,
    pub term: String,
    pub kind: ProjectKind,
    pub order: SearchOrder,
}

trait SourceFetch {
    async fn search(
        &self,
        cursor: Cursor,
        term: &str,
        request: &SearchRequest,
    ) -> Result<SourceWindow, String>;

    async fn hash_matches(&self, hashes: &[String]) -> Result<HashMatches, String>;

    async fn local(
        &self,
        provider: Provider,
        ids: Vec<String>,
        request: &SearchRequest,
    ) -> Result<Vec<ProjectSummary>, String>;
}

pub(super) async fn search(
    request: SearchRequest,
    cursor: Option<PageCursor>,
    paths: Option<&DataRoot>,
) -> Result<Lookup, String> {
    let names = names::cached_names(paths);
    let fetch = fetch::Catalogs {
        has_data_root: paths.is_some(),
    };
    let pairs = if cursor.is_none() {
        let (paths, names) = (paths.cloned(), names.clone());
        tokio::task::spawn_blocking(move || PairMap::load(paths.as_ref(), names.as_deref()))
            .await
            .map_err(|error| error.to_string())?
    } else {
        PairMap::default()
    };
    let (result, learned) = search_page(
        request,
        cursor,
        &fetch,
        names.as_deref(),
        !super::desktop_service::DesktopCurseForge.is_missing_key(),
        Arc::new(pairs),
    )
    .await?;
    if let Some(paths) = paths.filter(|_| !learned.is_empty()) {
        persist_pairs(paths.clone(), learned).await;
    }
    Ok(result)
}

async fn search_page(
    mut request: SearchRequest,
    cursor: Option<PageCursor>,
    fetch: &impl SourceFetch,
    names: Option<&NameIndex>,
    cf_configured: bool,
    pairs: Arc<PairMap>,
) -> Result<(Lookup, Vec<ProjectPair>), String> {
    if request.term.trim().is_empty() {
        request.order = SearchOrder::Downloads;
    }
    let rewritten = names.map_or_else(
        || request.term.clone(),
        |names| names.rewrite(&request.term),
    );
    let mut windows = 0;
    let (mut cursor, known) = match cursor {
        Some(cursor) => {
            let cursor = cursor.into_search()?;
            let known = cursor.pair_snapshot();
            (cursor, known)
        }
        None => {
            windows = 1;
            let cursor = first_window(
                &request,
                &rewritten,
                names,
                cf_configured,
                Arc::clone(&pairs),
                fetch,
            )
            .await?;
            (cursor, pairs)
        }
    };
    let mut items = collect_page(&mut cursor, &request, &rewritten, names, fetch, windows).await;
    let (next, sources, learned) = cursor.finish(&mut items, &known);
    Ok((
        Lookup::Search {
            page: Page { items, next },
            sources,
        },
        learned,
    ))
}

async fn collect_page(
    cursor: &mut SearchCursor,
    request: &SearchRequest,
    rewritten: &str,
    names: Option<&NameIndex>,
    fetch: &impl SourceFetch,
    mut windows: usize,
) -> Vec<ProjectSummary> {
    let mut items = Vec::with_capacity(WINDOW);
    while items.len() < WINDOW {
        match cursor.take() {
            Take::Item(item) => items.push(*item),
            Take::Refill(indices) if windows < MAX_WINDOWS_PER_PAGE => {
                fetch_windows(cursor, request, rewritten, names, fetch, indices).await;
                windows += 1;
            }
            Take::Refill(_) | Take::Done => break,
        }
    }
    items
}

async fn first_window(
    request: &SearchRequest,
    rewritten: &str,
    names: Option<&NameIndex>,
    cf_configured: bool,
    pairs: Arc<PairMap>,
    fetch: &impl SourceFetch,
) -> Result<SearchCursor, String> {
    let sources = sources_for(
        request.scope,
        request.kind,
        request.target.is_some(),
        cf_configured,
    );
    let mut cursor = SearchCursor::new(sources, request.order, pairs)?;
    let pending = cursor.ready();
    let providers: Vec<_> = pending.iter().map(Pending::provider).collect();
    let known = cursor.pair_snapshot();
    let (local, batch) = tokio::join!(
        local::rank(request, names, &providers, fetch),
        request_windows(pending, request, rewritten, names, fetch, &known),
    );
    cursor.apply(batch, Some(local));
    Ok(cursor)
}

async fn fetch_windows(
    cursor: &mut SearchCursor,
    request: &SearchRequest,
    rewritten: &str,
    names: Option<&NameIndex>,
    fetch: &impl SourceFetch,
    pending: Vec<Pending>,
) {
    let batch = request_windows(
        pending,
        request,
        rewritten,
        names,
        fetch,
        &cursor.pair_snapshot(),
    )
    .await;
    cursor.apply(batch, None);
}

async fn request_windows(
    pending: Vec<Pending>,
    request: &SearchRequest,
    rewritten: &str,
    names: Option<&NameIndex>,
    fetch: &impl SourceFetch,
    pairs: &PairMap,
) -> Vec<(Pending, Result<(SourceWindow, Vec<ProjectPair>), String>)> {
    join_all(
        pending
            .into_iter()
            .map(|source| request_window(source, request, rewritten, names, fetch, pairs)),
    )
    .await
}

async fn request_window(
    pending: Pending,
    request: &SearchRequest,
    rewritten: &str,
    names: Option<&NameIndex>,
    fetch: &impl SourceFetch,
    pairs: &PairMap,
) -> (Pending, Result<(SourceWindow, Vec<ProjectPair>), String>) {
    let term = if pending.provider() == Provider::BbsMc {
        request.term.as_str()
    } else {
        rewritten
    };
    let mut result = fetch_window(pending.cursor(), term, request, fetch, pairs).await;
    if let (Some(names), Ok((window, _))) = (names, &mut result) {
        window
            .items
            .iter_mut()
            .for_each(|item| names::describe_project(names, item));
    }
    (pending, result)
}

async fn fetch_window(
    cursor: Cursor,
    term: &str,
    request: &SearchRequest,
    fetch: &impl SourceFetch,
    known: &PairMap,
) -> Result<(SourceWindow, Vec<ProjectPair>), String> {
    let deadline = Instant::now() + SOURCE_TIMEOUT;
    let mut window = tokio::time::timeout_at(deadline, fetch.search(cursor, term, request))
        .await
        .map_err(|_| "The catalog source timed out.".to_owned())??;
    let candidates = std::mem::take(&mut window.sha1);
    let learned = hash_pairs(candidates, known, fetch, deadline).await;
    Ok((window, learned))
}
async fn within_source_timeout<T>(
    future: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    tokio::time::timeout(SOURCE_TIMEOUT, future)
        .await
        .map_err(|_| "The catalog source timed out.".to_owned())?
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/content_catalog/aggregate.rs"]
pub(in crate::desktop::content_catalog) mod tests;
