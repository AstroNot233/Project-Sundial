// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[tokio::test]
async fn source_failure_keeps_local_rows_and_is_terminal() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/backend/owners/content/content_names/names.sqlite3");
    let names = NameIndex::open(&fixture).unwrap();
    let fetch = Catalogs::default();
    fetch
        .local
        .borrow_mut()
        .insert(Modrinth, vec![project(Modrinth, "Example", 1)]);
    fetch
        .windows
        .borrow_mut()
        .insert((Modrinth, 0), Err("offline".into()));
    let forge = crate::desktop::curseforge::PageRequest::new(16, PAGE_SIZE).unwrap();
    fetch.window(
        CurseForge,
        0,
        (1..=32)
            .map(|id| project(CurseForge, id, 1))
            .take(WINDOW)
            .collect(),
        Some(Cursor::CurseForge(forge)),
    );
    fetch.window(
        CurseForge,
        16,
        (17..=32).map(|id| project(CurseForge, id, 1)).collect(),
        None,
    );
    let mut cursor = None;
    for first in [true, false] {
        let (page, sources) = expect_search(
            search_page(
                request("示例", ProjectKind::Mod),
                cursor,
                &fetch,
                Some(&names),
                true,
                Arc::default(),
            )
            .await,
        );
        assert_eq!(ids(&page).contains(&"Example"), first);
        assert_eq!(
            sources[0],
            (Modrinth, SourceStatus::Failed("offline".into()))
        );
        cursor = page.next;
    }
    assert_eq!(
        fetch
            .queries
            .borrow()
            .iter()
            .filter(|(source, ..)| *source == Modrinth)
            .count(),
        1
    );
}
