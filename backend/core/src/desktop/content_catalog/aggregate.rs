// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use axlauncher_content_names::NameIndex;
use futures::future::join_all;

use super::{
    Cursor, DataRoot, Lookup, PAGE_SIZE, Page, PageCursor, ProjectKind, ProjectSummary, Provider,
    SOURCE_TIMEOUT, SearchOrder, SearchScope, SearchTarget,
    identity::PairMap,
    model::{Pending, SearchCursor, SourceWindow, Take},
    names,
    sources::sources_for,
};

mod fetch;
mod local;

const WINDOW: usize = PAGE_SIZE as usize;
const MAX_WINDOWS_PER_PAGE: usize = 2;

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
    let pairs = cursor
        .is_none()
        .then(|| Arc::new(PairMap::from_names(names.as_deref())));
    search_page(
        request,
        cursor,
        &fetch,
        names.as_deref(),
        !super::desktop_service::DesktopCurseForge.is_missing_key(),
        pairs.unwrap_or_default(),
    )
    .await
}

async fn search_page(
    mut request: SearchRequest,
    cursor: Option<PageCursor>,
    fetch: &impl SourceFetch,
    names: Option<&NameIndex>,
    cf_configured: bool,
    pairs: Arc<PairMap>,
) -> Result<Lookup, String> {
    if request.term.trim().is_empty() {
        request.order = SearchOrder::Downloads;
    }
    let rewritten = names.map_or_else(
        || request.term.clone(),
        |names| names.rewrite(&request.term),
    );
    let (mut cursor, windows) = match cursor {
        Some(cursor) => (cursor.into_search()?, 0),
        None => (
            first_window(&request, &rewritten, names, cf_configured, pairs, fetch).await?,
            1,
        ),
    };
    let mut items = collect_page(&mut cursor, &request, &rewritten, names, fetch, windows).await;
    let (next, sources) = cursor.finish(&mut items);
    Ok(Lookup::Search {
        page: Page { items, next },
        sources,
    })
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
    let (local, batch) = tokio::join!(
        local::rank(request, names, &providers, fetch),
        request_windows(pending, request, rewritten, names, fetch),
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
    let batch = request_windows(pending, request, rewritten, names, fetch).await;
    cursor.apply(batch, None);
}

async fn request_windows(
    pending: Vec<Pending>,
    request: &SearchRequest,
    rewritten: &str,
    names: Option<&NameIndex>,
    fetch: &impl SourceFetch,
) -> Vec<(Pending, Result<SourceWindow, String>)> {
    join_all(
        pending
            .into_iter()
            .map(|source| request_window(source, request, rewritten, names, fetch)),
    )
    .await
}

async fn request_window(
    pending: Pending,
    request: &SearchRequest,
    rewritten: &str,
    names: Option<&NameIndex>,
    fetch: &impl SourceFetch,
) -> (Pending, Result<SourceWindow, String>) {
    let term = if pending.provider() == Provider::BbsMc {
        request.term.as_str()
    } else {
        rewritten
    };
    let mut result = within_source_timeout(fetch.search(pending.cursor(), term, request)).await;
    if let (Some(names), Ok(window)) = (names, &mut result) {
        window
            .items
            .iter_mut()
            .for_each(|item| names::describe_project(names, item));
    }
    (pending, result)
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
