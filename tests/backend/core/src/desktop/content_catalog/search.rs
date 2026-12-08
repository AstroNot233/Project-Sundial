// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::desktop::content_catalog::Cursor;
use axlauncher_storage::DataDir;

fn project(id: &str) -> ProjectSummary {
    ProjectSummary {
        id: id.into(),
        name: id.into(),
        name_zh: None,
        name_en: None,
        slug: None,
        summary: String::new(),
        icon_url: None,
        kinds: Vec::new(),
        downloads: None,
        updated: None,
        categories: Vec::new(),
    }
}

async fn local_projects(ids: Vec<String>) -> Result<Vec<LocalProject>, &'static str> {
    assert_eq!(ids, ["Example", "Sample", "Tool"]);
    Ok([("Tool", 100), ("Sample", 200), ("Example", 1)]
        .into_iter()
        .map(|(id, downloads)| LocalProject {
            summary: project(id),
            downloads,
            featured: false,
        })
        .collect())
}

fn ids(page: &Page<ProjectSummary>) -> Vec<&str> {
    page.items.iter().map(|item| item.id.as_str()).collect()
}

#[tokio::test]
async fn bundled_create_names_find_the_original_project_in_both_catalogs() {
    let root = tempfile::tempdir().unwrap();
    let names = NameIndex::embedded(&DataDir::isolated(root.path()).unwrap()).unwrap();
    for (provider, create, fabric, minimap) in [
        (Provider::Modrinth, "LNytGWDc", "Xbc0uyRg", "1bokaNcj"),
        (Provider::CurseForge, "328085", "624165", "263420"),
    ] {
        assert_create_search(&names, provider, create, fabric, minimap, "Create").await;
        assert_create_search(&names, provider, create, fabric, minimap, "机械动力").await;
    }
}

async fn assert_create_search(
    names: &NameIndex,
    provider: Provider,
    create: &str,
    fabric: &str,
    minimap: &str,
    term: &str,
) {
    let result = merge(
        names,
        provider,
        term.to_owned(),
        Some(SearchSort::Downloads),
        None,
        |term, _| async move {
            assert_eq!(term, "Create");
            Ok::<_, &str>(Page {
                items: vec![project(minimap), project(create)],
                next: None,
            })
        },
        |ids| async move {
            assert!(ids.iter().any(|id| id == create));
            assert!(ids.iter().any(|id| id == fabric));
            Ok(vec![LocalProject {
                summary: project(create),
                featured: true,
                downloads: 0,
            }])
        },
    )
    .await
    .unwrap();
    let Lookup::Search {
        page,
        remote_incomplete: false,
    } = result
    else {
        panic!("expected project search")
    };
    assert_eq!(ids(&page), [create, minimap]);
    assert_eq!(page.items[0].name_zh.as_deref(), Some("机械动力"));
}

#[tokio::test]
async fn bilingual_matches_precede_remote_results_and_are_deduplicated_on_later_pages() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/backend/owners/content/content_names/names.sqlite3");
    let names = NameIndex::open(&fixture).unwrap();
    let first = merge(
        &names,
        Provider::Modrinth,
        "示例".into(),
        Some(SearchSort::Downloads),
        None,
        |term, cursor| async move {
            assert_eq!(term, "Example");
            assert!(cursor.is_none());
            Ok::<_, &str>(Page {
                items: vec![project("Remote"), project("Example")],
                next: Some(PageCursor::new(Cursor::Modrinth(16))),
            })
        },
        local_projects,
    )
    .await
    .unwrap();
    let Lookup::Search {
        page: first,
        remote_incomplete: false,
    } = first
    else {
        panic!("expected project search")
    };
    assert_eq!(ids(&first), ["Example", "Sample", "Tool", "Remote"]);
    assert_eq!(first.items[0].name_zh.as_deref(), Some("示例"));
    let second = merge(
        &names,
        Provider::Modrinth,
        "示例".into(),
        None,
        first.next,
        |_, _| async {
            Ok::<_, &str>(Page {
                items: vec![project("Example"), project("Other")],
                next: None,
            })
        },
        |_| async { panic!("local projects should only be fetched for the first page") },
    )
    .await
    .unwrap();
    let Lookup::Search {
        page: second,
        remote_incomplete: false,
    } = second
    else {
        panic!("expected project search")
    };
    assert_eq!(ids(&second), ["Other"]);
}

#[tokio::test]
async fn local_search_results_expose_a_remote_search_failure() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/backend/owners/content/content_names/names.sqlite3");
    let names = NameIndex::open(&fixture).unwrap();
    let result = merge(
        &names,
        Provider::Modrinth,
        "示例".into(),
        None,
        None,
        |_, _| async { Err("unavailable") },
        local_projects,
    )
    .await
    .unwrap();
    let Lookup::Search {
        page,
        remote_incomplete: true,
    } = result
    else {
        panic!("expected partial results")
    };
    assert!(ids(&page).contains(&"Example"));
}
