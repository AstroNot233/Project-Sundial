// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

fn fixture() -> NameIndex {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../tests/backend/owners/content/content_names/names.sqlite3");
    NameIndex::open(&path).unwrap()
}

#[test]
fn search_orders_exact_abbreviations_names_prefixes_tags_and_substrings() {
    let index = fixture();
    let results = index.search("c-r", Some(Platform::Modrinth));
    assert_eq!(results[0].tier(), Tier::Abbreviation);
    assert_eq!(results[0].names().en(), Some("Create"));
    let results = index.search("机械动力", Some(Platform::Modrinth));
    assert_eq!(
        results.iter().map(|item| item.tier()).collect::<Vec<_>>(),
        [Tier::Name, Tier::ChinesePrefix, Tier::Tag]
    );
    assert_eq!(index.suggest("addon", None, 1)[0].tier(), Tier::Contains);
    assert_eq!(
        index.segment("CR自动化 机械动力"),
        ["CR", "自动化", "机械动力"]
    );
}

#[test]
fn paired_projects_share_names_and_keep_their_provider_ids() {
    let index = fixture();
    let modern = ProjectRef::new(Platform::Modrinth, "Create");
    let forge = ProjectRef::new(Platform::CurseForge, 100);
    assert_eq!(index.counterparts(&modern).collect::<Vec<_>>(), [&forge]);
    assert_eq!(index.names(&modern), index.names(&forge));
    assert_eq!(index.pairs().collect::<Vec<_>>(), [(&modern, &forge)]);
}

#[test]
fn mixed_terms_and_rewrites_use_the_same_index() {
    let index = fixture();
    let hits = index.search("机械动力 附属", Some(Platform::Modrinth));
    assert_eq!(hits.first().unwrap().project().id(), "Addon");
    assert_eq!(index.rewrite("CR 自动化"), "Create 自动化");
}

#[test]
fn cache_is_extracted_reused_and_replaced_when_the_bundled_hash_changes() {
    use axlauncher_storage::{DataDir, DataPath, Document};
    use std::fs;

    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let path = Document::ContentNamesIndex.path(data.path(DataPath::Cache));
    assert!(!path.exists());
    let first = NameIndex::embedded(&data).unwrap();
    let original = fs::read(&path).unwrap();
    assert!(original.starts_with(b"SQLite format 3\0"));
    let again = NameIndex::embedded(&data).unwrap();
    assert!(std::sync::Arc::ptr_eq(&first, &again));

    let other_root = tempfile::tempdir().unwrap();
    let other = DataDir::isolated(other_root.path()).unwrap();
    let other_path = Document::ContentNamesIndex.path(other.path(DataPath::Cache));
    fs::create_dir_all(other.path(DataPath::Cache)).unwrap();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../tests/backend/owners/content/content_names/names.sqlite3");
    fs::copy(fixture, &other_path).unwrap();
    assert_ne!(fs::read(&other_path).unwrap(), original);
    NameIndex::embedded(&other).unwrap();
    assert_eq!(fs::read(other_path).unwrap(), original);
}
