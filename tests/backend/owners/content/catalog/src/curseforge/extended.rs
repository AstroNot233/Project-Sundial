use super::*;

#[test]
fn fingerprint_queries_split_input_and_preserve_exact_collisions() {
    let inputs: Vec<_> = (0..=51).rev().chain([0, 51]).collect();
    let first: Vec<_> = (0..50).collect();
    let client = catalog([
        fingerprint_response(
            &first,
            json!({"isCacheBuilt": true, "exactMatches": [matched(0, 17), matched(0, 18)],
                "partialMatches": [matched(1, 19)]}),
        ),
        fingerprint_response(
            &[50, 51],
            json!({"isCacheBuilt": true, "exactMatches": [matched(51, 20)]}),
        ),
    ]);
    let result = block_on(client.match_fingerprints(&inputs)).unwrap();
    assert_eq!(result.keys().copied().collect::<Vec<_>>(), [0, 51]);
    assert_eq!(
        result[&0].iter().map(|file| file.id).collect::<Vec<_>>(),
        [17, 18]
    );
    assert_eq!(result[&51][0].id, 20);
    assert!(block_on(client.match_fingerprints(&[])).unwrap().is_empty());
    assert!(client.network.exchanges.borrow().is_empty());
}

#[test]
fn fingerprint_lookup_keeps_valid_matches_when_the_response_contains_unrelated_files() {
    let mut foreign = matched(10, 18);
    foreign["file"]["gameId"] = json!(1);
    let client = catalog([fingerprint_response(
        &[9, 10, 11],
        json!({"isCacheBuilt": true, "exactMatches": [foreign, matched(12, 19), matched(9, 17)]}),
    )]);
    let result = block_on(client.match_fingerprints(&[10, 9, 11])).unwrap();
    assert_eq!(result.keys().copied().collect::<Vec<_>>(), [9]);
    assert_eq!(result[&9][0].id, 17);
}

#[test]
fn fingerprint_lookup_distinguishes_an_unready_index_and_invalid_results() {
    let expected = [
        (
            json!({"isCacheBuilt": false, "exactMatches": []}),
            CatalogError::FingerprintIndexUnavailable,
        ),
        (
            json!({"isCacheBuilt": true, "exactMatches": [{"id": 25, "file": matched(9, 17)["file"]}]}),
            CatalogError::InvalidResponse,
        ),
    ];
    for (response, error) in expected {
        let catalog = catalog([fingerprint_response(&[9], response)]);
        assert_eq!(
            block_on(catalog.match_fingerprints(&[9])).unwrap_err(),
            error
        );
    }
}

fn fingerprint_response(fingerprints: &[u32], data: Value) -> Exchange {
    Exchange {
        body: Some(json!({"fingerprints": fingerprints})),
        ..get("/fingerprints/432", data)
    }
}

fn matched(fingerprint: u32, id: u32) -> Value {
    let mut file = file();
    file["fileFingerprint"] = json!(fingerprint);
    file["id"] = json!(id);
    json!({"id": 24, "file": file})
}

#[test]
fn filtered_queries_return_remote_authors_icons_and_compatible_file_fields() {
    let mut project = project();
    project["authors"] =
        json!([{"id": 7, "name": "Example author", "url": "https://example.invalid"}]);
    project["logo"] = json!({"url": "https://example.invalid/logo.png", "thumbnailUrl": null});
    let mut file = file();
    file["fileDate"] = json!("2026-11-26T01:00:00Z");
    file["releaseType"] = json!(2);
    file["dependencies"] = json!([{"modId": 7, "relationType": 3}]);
    let client = catalog([
        page(
            "/mods/search?gameId=432&classId=6&categoryId=8&slug=example&gameVersion=1.21.1&modLoaderTypes=%5B4%5D&sortField=3&sortOrder=desc&index=0&pageSize=5",
            vec![project],
            0,
            5,
            1,
        ),
        page(
            "/mods/24/files?gameVersion=1.21.1&modLoaderType=4&gameVersionTypeId=9&index=0&pageSize=5",
            vec![file],
            0,
            5,
            1,
        ),
    ]);
    let page = PageRequest::new(0, 5).unwrap();
    let search = Search::new("", page)
        .unwrap()
        .with_class(6)
        .unwrap()
        .with_category(8)
        .unwrap()
        .with_slug("example")
        .unwrap()
        .with_game_version("1.21.1")
        .unwrap()
        .with_loaders(vec![ModLoaderType::Fabric])
        .unwrap()
        .with_sort(SearchSort::LastUpdated, SortOrder::Descending);
    let projects = block_on(client.search(search)).unwrap();
    assert_eq!(projects.items[0].authors[0].name, "Example author");
    assert_eq!(
        projects.items[0].logo.as_ref().unwrap().url,
        "https://example.invalid/logo.png"
    );
    let filters = FileFilters {
        game_version: Some("1.21.1".into()),
        loader: Some(ModLoaderType::Fabric),
        game_version_type_id: Some(9),
    };
    let files = block_on(client.list_files_filtered(24, page, &filters)).unwrap();
    assert_eq!(
        files.items[0].file_date.as_deref(),
        Some("2026-11-26T01:00:00Z")
    );
    assert_eq!(files.items[0].release_type, Some(FileReleaseType::Beta));
    assert_eq!(files.items[0].dependencies[0].mod_id, 7);
    assert!(client.network.exchanges.borrow().is_empty());
}
