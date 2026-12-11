// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::desktop::content_catalog::identity::SourceRef;

#[tokio::test]
async fn known_counterpart_is_shown_without_its_result_and_skipped_on_the_next_page() {
    let fetch = Catalogs::default();
    let more = crate::desktop::curseforge::PageRequest::new(16, PAGE_SIZE).unwrap();
    fetch.window(Modrinth, 0, vec![project(Modrinth, "alpha", 900)], None);
    fetch.window(
        CurseForge,
        0,
        (100..116).map(|id| project(CurseForge, id, 0)).collect(),
        Some(Cursor::CurseForge(more)),
    );
    fetch.window(CurseForge, 16, vec![project(CurseForge, "42", 10)], None);
    let pair = (
        SourceRef(Modrinth, "alpha".into()).project_ref().unwrap(),
        SourceRef(CurseForge, "42".into()).project_ref().unwrap(),
    );
    let known = Arc::new(PairMap::from_pairs(&[pair]));
    let Lookup::Search { page, .. } = search_page(
        request("example", ProjectKind::Mod),
        None,
        &fetch,
        None,
        true,
        known,
    )
    .await
    .unwrap() else {
        panic!("expected search results");
    };
    assert_eq!(page.items[0].counterpart, Some((CurseForge, "42".into())));
    assert_eq!(page.items[0].downloads, Some(900));
    let Lookup::Search { page, .. } = search_page(
        request("example", ProjectKind::Mod),
        page.next,
        &fetch,
        None,
        true,
        Arc::default(),
    )
    .await
    .unwrap() else {
        panic!("expected search results");
    };
    assert_eq!(ids(&page), ["115"]);
    assert!(page.next.is_none());
}

#[tokio::test]
async fn only_confirmed_pairs_fuse_projects_with_matching_names() {
    let fetch = Catalogs::default();
    for (source, id) in [(Modrinth, "modern"), (CurseForge, "42")] {
        let mut item = project(source, id, 10);
        item.slug = Some("example".into());
        item.name = "Example project".into();
        fetch.window(source, 0, vec![item], None);
    }
    let (page, _) = expect_search(
        search_page(
            request("example", ProjectKind::Mod),
            None,
            &fetch,
            None,
            true,
            Arc::default(),
        )
        .await,
    );
    assert_eq!(ids(&page), ["modern", "42"]);
    assert!(page.items.iter().all(|item| item.counterpart.is_none()));
}

#[tokio::test]
async fn confirmed_counterparts_in_the_same_window_contribute_to_one_result() {
    let fetch = Catalogs::default();
    fetch.window(
        Modrinth,
        0,
        vec![
            project(Modrinth, "other", 900),
            project(Modrinth, "alpha", 50),
        ],
        None,
    );
    fetch.window(CurseForge, 0, vec![project(CurseForge, "42", 500)], None);
    let pair = (
        SourceRef(Modrinth, "alpha".into()).project_ref().unwrap(),
        SourceRef(CurseForge, "42".into()).project_ref().unwrap(),
    );
    let (page, _) = expect_search(
        search_page(
            request("example", ProjectKind::Mod),
            None,
            &fetch,
            None,
            true,
            Arc::new(PairMap::from_pairs(&[pair])),
        )
        .await,
    );
    assert_eq!(ids(&page), ["42", "other"]);
    assert_eq!(page.items[0].counterpart, Some((Modrinth, "alpha".into())));
    assert_eq!(page.items[0].downloads, Some(500));
}
