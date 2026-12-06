use super::*;

#[test]
fn numeric_project_lookup_checks_both_the_game_and_project_identity() {
    let mut foreign = project();
    foreign["gameId"] = json!(1);
    let mut wrong_id = project();
    wrong_id["id"] = json!(25);
    let client = catalog([get("/mods/24", foreign), get("/mods/24", wrong_id)]);
    for _ in 0..2 {
        assert_eq!(
            block_on(client.get_mod(24)).unwrap_err(),
            CatalogError::InvalidResponse
        );
    }
    assert!(client.network.exchanges.borrow().is_empty());
}

const SLUG_QUERY: &str = concat!(
    "/mods/search?gameId=432&classId=6&slug=example",
    "&sortField=6&sortOrder=desc&index=0&pageSize=2"
);

#[test]
fn searches_across_multiple_categories_and_minecraft_versions() {
    let endpoint = concat!(
        "/mods/search?gameId=432&categoryIds=%5B8%2C9%5D",
        "&gameVersions=%5B%221.21.1%22%2C%221.21.4%22%5D",
        "&modLoaderTypes=%5B4%2C5%5D&gameVersionTypeId=10&sortField=6&sortOrder=desc&index=0&pageSize=5"
    );
    let client = catalog([page(endpoint, vec![project()], 0, 5, 1)]);
    let pagination = PageRequest::new(0, 5).unwrap();
    let search = Search::new("", pagination)
        .unwrap()
        .with_categories(vec![8, 9])
        .unwrap()
        .with_game_versions(vec!["1.21.1".into(), "1.21.4".into()])
        .unwrap()
        .with_game_version_type(10)
        .unwrap()
        .with_loaders(vec![ModLoaderType::Fabric, ModLoaderType::Quilt])
        .unwrap();
    assert_eq!(block_on(client.search(search)).unwrap().items[0].id, 24);
    assert!(client.network.exchanges.borrow().is_empty());
    assert!(
        Search::new("", pagination)
            .unwrap()
            .with_categories(vec![2; 11])
            .is_err()
    );
    assert!(
        Search::new("", pagination)
            .unwrap()
            .with_game_versions(vec!["1.21.1".into(); 5])
            .is_err()
    );
    assert!(
        Search::new("", pagination)
            .unwrap()
            .with_loaders(vec![ModLoaderType::Fabric; 6])
            .is_err()
    );
}

#[test]
fn looks_up_a_project_by_slug_and_rejects_missing_or_ambiguous_matches() {
    let mut detailed = project();
    detailed["links"]["sourceUrl"] = json!("https://example.invalid/source");
    detailed["categories"] = json!([{
        "id": 8, "gameId": 432, "name": "Technology", "slug": "technology",
        "iconUrl": "https://example.invalid/category.png"
    }]);
    detailed["screenshots"] = json!([{"id": 7, "url": "https://example.invalid/image.png"}]);
    detailed["downloadCount"] = json!(4_294_967_297u64);
    let client = catalog([
        page(SLUG_QUERY, vec![detailed], 0, 2, 1),
        page(SLUG_QUERY, vec![], 0, 2, 0),
        page(SLUG_QUERY, vec![project(), project()], 0, 2, 2),
    ]);
    let project = block_on(client.get_mod_by_slug("example", Some(6))).unwrap();
    assert_eq!(
        project.links.source_url.as_deref(),
        Some("https://example.invalid/source")
    );
    assert_eq!(project.categories[0].slug, "technology");
    assert_eq!(project.screenshots[0].id, 7);
    assert_eq!(project.download_count, Some(4_294_967_297));
    assert_eq!(
        block_on(client.get_mod_by_slug("example", Some(6))).unwrap_err(),
        CatalogError::NotFound
    );
    assert_eq!(
        block_on(client.get_mod_by_slug("example", Some(6))).unwrap_err(),
        CatalogError::InvalidResponse
    );
    assert!(client.network.exchanges.borrow().is_empty());
}

#[test]
fn content_class_disambiguates_a_slug_shared_by_a_mod_and_a_resource_pack() {
    const ANY_CLASS: &str = concat!(
        "/mods/search?gameId=432&slug=example",
        "&sortField=6&sortOrder=desc&index=0&pageSize=2"
    );
    const RESOURCE_PACK: &str = concat!(
        "/mods/search?gameId=432&classId=12&slug=example",
        "&sortField=6&sortOrder=desc&index=0&pageSize=2"
    );
    let mut pack = project();
    pack["id"] = json!(25);
    pack["classId"] = json!(12);
    let client = catalog([
        page(ANY_CLASS, vec![project(), pack.clone()], 0, 2, 2),
        page(RESOURCE_PACK, vec![pack.clone()], 0, 2, 1),
        page(ANY_CLASS, vec![pack], 0, 2, 1),
    ]);
    assert_eq!(
        block_on(client.get_mod_by_slug("example", None)).unwrap_err(),
        CatalogError::AmbiguousSlug
    );
    assert_eq!(
        block_on(client.get_mod_by_slug("example", Some(12)))
            .unwrap()
            .id,
        25
    );
    assert_eq!(
        block_on(client.get_mod_by_slug("example", None))
            .unwrap()
            .id,
        25
    );
    assert!(client.network.exchanges.borrow().is_empty());
}

#[test]
fn minecraft_version_groups_include_ids_accepted_by_file_filters() {
    let mut published = file();
    published["sortableGameVersions"] =
        json!([{"gameVersionName": "1.21.1", "gameVersionTypeId": 10}]);
    published["isServerPack"] = json!(false);
    published["serverPackFileId"] = json!(18);
    let client = catalog([
        get(
            "/games/432/versions",
            json!([{"type": 10, "versions": ["1.21.1"]}]),
        ),
        get(
            "/games/432/version-types",
            json!([{"id": 10, "gameId": 432, "name": "Minecraft 1.21", "slug": "minecraft-121"}]),
        ),
        page(
            "/mods/24/files?gameVersion=1.21.1&gameVersionTypeId=10&index=0&pageSize=5",
            vec![published],
            0,
            5,
            1,
        ),
    ]);
    let groups = block_on(client.game_versions()).unwrap();
    let types = block_on(client.game_version_types()).unwrap();
    let filters = FileFilters {
        game_version: groups[0].versions.first().cloned(),
        game_version_type_id: Some(types[0].id),
        ..FileFilters::default()
    };
    let result =
        block_on(client.list_files_filtered(24, PageRequest::new(0, 5).unwrap(), &filters))
            .unwrap();
    assert_eq!(
        result.items[0].sortable_game_versions[0].game_version_type_id,
        Some(groups[0].version_type_id)
    );
    assert_eq!(result.items[0].server_pack_file_id, Some(18));
    assert!(client.network.exchanges.borrow().is_empty());
}
