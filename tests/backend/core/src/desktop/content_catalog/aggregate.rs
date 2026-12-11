// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{cell::RefCell, collections::BTreeMap};

use super::*;
use crate::desktop::content_catalog::{SkipReason, SourceStatus};
use Provider::{BbsMc, CurseForge, Modrinth};

#[path = "aggregate/identity.rs"]
mod identity;

#[path = "aggregate/failure.rs"]
mod failure;

type MockWindows = BTreeMap<(Provider, usize), Result<SourceWindow, String>>;

#[derive(Default)]
struct Catalogs {
    windows: RefCell<MockWindows>,
    queries: RefCell<Vec<(Provider, usize, String, SearchOrder)>>,
    local: RefCell<BTreeMap<Provider, Vec<ProjectSummary>>>,
    hashes: HashMatches,
}

impl SourceFetch for Catalogs {
    async fn search(
        &self,
        cursor: Cursor,
        term: &str,
        request: &SearchRequest,
    ) -> Result<SourceWindow, String> {
        let provider = match cursor {
            Cursor::Modrinth(_) => Modrinth,
            Cursor::CurseForge(_) => CurseForge,
            Cursor::BbsMc(_) => BbsMc,
        };
        let offset = cursor.rank_offset();
        self.queries
            .borrow_mut()
            .push((provider, offset, term.to_owned(), request.order));
        self.windows
            .borrow_mut()
            .remove(&(provider, offset))
            .expect("expected remote request")
    }

    async fn local(
        &self,
        provider: Provider,
        ids: Vec<String>,
        _: &SearchRequest,
    ) -> Result<Vec<ProjectSummary>, String> {
        let rows = self
            .local
            .borrow_mut()
            .remove(&provider)
            .expect("expected local lookup");
        assert!(rows.iter().all(|row| ids.contains(&row.id)));
        Ok(rows)
    }

    async fn hash_matches(&self, hashes: &[String]) -> Result<HashMatches, String> {
        Ok(self
            .hashes
            .iter()
            .filter(|(hash, _)| hashes.contains(*hash))
            .map(|(hash, project)| (hash.clone(), project.clone()))
            .collect())
    }
}

impl Catalogs {
    fn window(
        &self,
        provider: Provider,
        offset: usize,
        items: Vec<ProjectSummary>,
        next: Option<Cursor>,
    ) {
        self.windows.borrow_mut().insert(
            (provider, offset),
            Ok(SourceWindow {
                items,
                next,
                sha1: Vec::new(),
            }),
        );
    }
}

pub(in crate::desktop::content_catalog) fn project(
    source: Provider,
    id: impl ToString,
    downloads: u64,
) -> ProjectSummary {
    let id = id.to_string();
    ProjectSummary {
        source,
        counterpart: None,
        name: id.clone(),
        id,
        name_zh: None,
        name_en: None,
        slug: None,
        summary: String::new(),
        icon_url: None,
        kinds: Vec::new(),
        downloads: Some(downloads),
        updated: None,
        categories: Vec::new(),
    }
}

fn request(term: &str, kind: ProjectKind) -> SearchRequest {
    SearchRequest {
        scope: SearchScope::All,
        target: None,
        term: term.into(),
        kind,
        order: SearchOrder::Automatic,
    }
}

fn ids(page: &Page<ProjectSummary>) -> Vec<&str> {
    page.items.iter().map(|item| item.id.as_str()).collect()
}

fn expect_search(
    result: Result<(Lookup, Vec<ProjectPair>), String>,
) -> (Page<ProjectSummary>, Vec<(Provider, SourceStatus)>) {
    let (Lookup::Search { page, sources }, _) = result.unwrap() else {
        panic!("expected search results");
    };
    (page, sources)
}

#[tokio::test]
async fn bundled_create_names_find_projects_in_both_catalogs() {
    let names = axlauncher_content_names::embedded().unwrap();
    for (provider, create, minimap) in [
        (Modrinth, "LNytGWDc", "1bokaNcj"),
        (CurseForge, "328085", "263420"),
    ] {
        assert_create_match(&names, provider, create, minimap, "Create").await;
        assert_create_match(&names, provider, create, minimap, "机械动力").await;
    }
}

async fn assert_create_match(
    names: &NameIndex,
    provider: Provider,
    create: &str,
    minimap: &str,
    term: &str,
) {
    let fetch = Catalogs::default();
    fetch.window(
        provider,
        0,
        vec![
            project(provider, minimap, 20),
            project(provider, create, 10),
        ],
        None,
    );
    fetch
        .local
        .borrow_mut()
        .insert(provider, vec![project(provider, create, 10)]);
    let mut request = request(term, ProjectKind::Mod);
    request.scope = SearchScope::Only(provider);
    let (page, sources) =
        expect_search(search_page(request, None, &fetch, Some(names), true, Arc::default()).await);
    assert_eq!(sources, [(provider, SourceStatus::Ok)]);
    assert_eq!(ids(&page), [create, minimap]);
    assert_eq!(page.items[0].name_zh.as_deref(), Some("机械动力"));
    assert_eq!(fetch.queries.borrow()[0].2, "Create");
}

#[tokio::test]
async fn automatic_pagination_drains_fused_windows_before_fetching_more() {
    let fetch = Catalogs::default();
    let forge = crate::desktop::curseforge::PageRequest::new(16, PAGE_SIZE).unwrap();
    fetch.window(
        Modrinth,
        0,
        (0..16)
            .map(|rank| project(Modrinth, format!("m{rank}"), 0))
            .collect(),
        Some(Cursor::Modrinth(16)),
    );
    fetch.window(
        CurseForge,
        0,
        (0..16)
            .map(|rank| project(CurseForge, format!("c{rank}"), 0))
            .collect(),
        Some(Cursor::CurseForge(forge)),
    );
    let mut cursor = None;
    for first_rank in [0, 8] {
        let (page, _) = expect_search(
            search_page(
                request("example", ProjectKind::Mod),
                cursor,
                &fetch,
                None,
                true,
                Arc::default(),
            )
            .await,
        );
        let expected: Vec<_> = (first_rank..first_rank + 8)
            .flat_map(|rank| [format!("m{rank}"), format!("c{rank}")])
            .collect();
        assert_eq!(ids(&page), expected);
        assert_eq!(fetch.queries.borrow().len(), 2);
        cursor = page.next;
    }
    assert!(cursor.is_some());
}

#[tokio::test]
async fn two_windows_can_return_a_short_page_and_later_reach_exhaustion() {
    let fetch = Catalogs::default();
    for offset in [0, 16] {
        fetch.window(
            Modrinth,
            offset,
            vec![project(Modrinth, "same", 0); WINDOW],
            Some(Cursor::Modrinth((offset + WINDOW) as u32)),
        );
    }
    fetch.window(
        Modrinth,
        32,
        vec![project(Modrinth, "same", 0), project(Modrinth, "new", 0)],
        None,
    );
    let (Lookup::Search { page, sources }, _) = search_page(
        request("example", ProjectKind::Mod),
        None,
        &fetch,
        None,
        false,
        Arc::default(),
    )
    .await
    .unwrap() else {
        panic!("expected search results");
    };
    assert_eq!(ids(&page), ["same"]);
    assert_eq!(
        sources,
        [
            (Modrinth, SourceStatus::Ok),
            (CurseForge, SourceStatus::Skipped(SkipReason::MissingApiKey))
        ]
    );
    assert_eq!(fetch.queries.borrow().len(), 2);
    let (Lookup::Search { page, .. }, _) = search_page(
        request("example", ProjectKind::Mod),
        page.next,
        &fetch,
        None,
        false,
        Arc::default(),
    )
    .await
    .unwrap() else {
        panic!("expected search results");
    };
    assert_eq!(ids(&page), ["new"]);
    assert!(page.next.is_none());
}

#[tokio::test]
async fn empty_search_refills_only_the_source_with_an_empty_download_queue() {
    let fetch = Catalogs::default();
    fetch.window(
        Modrinth,
        0,
        vec![project(Modrinth, "largest", 100)],
        Some(Cursor::Modrinth(16)),
    );
    fetch.window(CurseForge, 0, vec![project(CurseForge, "2", 80)], None);
    fetch.window(
        Modrinth,
        16,
        vec![
            project(Modrinth, "middle", 90),
            project(Modrinth, "last", 10),
        ],
        None,
    );
    let (Lookup::Search { page, .. }, _) = search_page(
        request("", ProjectKind::Mod),
        None,
        &fetch,
        None,
        true,
        Arc::default(),
    )
    .await
    .unwrap() else {
        panic!("expected search results");
    };
    assert_eq!(ids(&page), ["largest", "middle", "2", "last"]);
    assert!(page.next.is_none());
    assert_eq!(
        *fetch.queries.borrow(),
        [
            (Modrinth, 0, "".into(), SearchOrder::Downloads),
            (CurseForge, 0, "".into(), SearchOrder::Downloads),
            (Modrinth, 16, "".into(), SearchOrder::Downloads)
        ]
    );
}

#[tokio::test]
async fn bbsmc_receives_the_raw_term() {
    let names = axlauncher_content_names::embedded().unwrap();
    let fetch = Catalogs::default();
    fetch.local.borrow_mut().insert(Modrinth, Vec::new());
    fetch.window(Modrinth, 0, Vec::new(), None);
    fetch.window(BbsMc, 0, Vec::new(), None);
    search_page(
        request("机械动力", ProjectKind::Modpack),
        None,
        &fetch,
        Some(&names),
        false,
        Arc::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        fetch
            .queries
            .borrow()
            .iter()
            .map(|(source, _, term, _)| (*source, term.as_str()))
            .collect::<Vec<_>>(),
        [(Modrinth, "Create"), (BbsMc, "机械动力")]
    );
}
