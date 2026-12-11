// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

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
    let (Lookup::Search { page, .. }, _) = search_page(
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
    let (Lookup::Search { page, .. }, _) = search_page(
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
async fn newly_matched_hash_pairs_fuse_the_current_window() {
    let fetch = Catalogs {
        hashes: [("hash".into(), "alpha".into())].into(),
        ..Catalogs::default()
    };
    fetch.window(
        Modrinth,
        0,
        vec![
            project(Modrinth, "other", 900),
            project(Modrinth, "alpha", 50),
        ],
        None,
    );
    fetch.windows.borrow_mut().insert(
        (CurseForge, 0),
        Ok(SourceWindow {
            items: vec![project(CurseForge, "42", 500)],
            next: None,
            sha1: vec![("42".into(), vec!["hash".into()])],
        }),
    );
    let (Lookup::Search { page, .. }, learned) = search_page(
        request("example", ProjectKind::Mod),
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
    assert_eq!(ids(&page), ["42", "other"]);
    assert_eq!(page.items[0].counterpart, Some((Modrinth, "alpha".into())));
    assert_eq!(page.items[0].downloads, Some(500));
    assert_eq!(learned[0].0.id(), "alpha");
    assert_eq!(learned[0].1.id(), "42");
}

#[tokio::test]
async fn newly_learned_counterpart_is_suppressed_if_its_project_was_already_shown() {
    let fetch = Catalogs {
        hashes: [("hash".into(), "alpha".into())].into(),
        ..Catalogs::default()
    };
    let mut modern = vec![project(Modrinth, "alpha", 100)];
    modern.extend((1..16).map(|id| project(Modrinth, id, 0)));
    fetch.window(Modrinth, 0, modern, None);
    let next = crate::desktop::curseforge::PageRequest::new(16, PAGE_SIZE).unwrap();
    fetch.window(
        CurseForge,
        0,
        vec![project(CurseForge, "10", 1)],
        Some(Cursor::CurseForge(next)),
    );
    fetch.windows.borrow_mut().insert(
        (CurseForge, 16),
        Ok(SourceWindow {
            items: vec![project(CurseForge, "42", 500)],
            next: None,
            sha1: vec![("42".into(), vec!["hash".into()])],
        }),
    );
    let (Lookup::Search { page, .. }, _) = search_page(
        request("example", ProjectKind::Mod),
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
    assert_eq!(page.items[0].id, "alpha");
    let (Lookup::Search { page, .. }, learned) = search_page(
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
    assert_eq!(ids(&page), ["15"]);
    assert!(page.next.is_none());
    assert_eq!(learned.len(), 1);
}
