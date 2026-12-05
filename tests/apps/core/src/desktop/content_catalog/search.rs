// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::desktop::content_catalog::Cursor;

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
    }
}

async fn local_projects(ids: Vec<String>) -> Result<Vec<LocalProject>, &'static str> {
    assert_eq!(ids, ["Example", "Tool"]);
    Ok([("Tool", 100), ("Example", 1)]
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
async fn bilingual_matches_precede_remote_results_and_are_deduplicated_on_later_pages() {
    let names = NameIndex::from_tsv(concat!(
        "zh\ten\tabbr\ttags\tprojects\tpairs\n",
        "示例\tExample\tEX\t工具\tmodrinth:Example\t\n",
        "示例工具\tExample Tool\tET\t工具\tmodrinth:Tool\t\n",
    ))
    .unwrap();
    let first = merge_with(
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
    let Lookup::Search(first) = first else {
        panic!("expected project search")
    };
    assert_eq!(ids(&first), ["Example", "Tool", "Remote"]);
    assert_eq!(first.items[0].name_zh.as_deref(), Some("示例"));
    let second = merge_with(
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
    let Lookup::Search(second) = second else {
        panic!("expected project search")
    };
    assert_eq!(ids(&second), ["Other"]);
}
