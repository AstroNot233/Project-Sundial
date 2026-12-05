// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn project_metadata_decodes_latest_files_and_optional_loaders() {
    let project: Mod = serde_json::from_str(
        r#"{
        "id": 17, "gameId": 432, "name": "Example", "slug": "example",
        "summary": "Example content", "links": {}, "mainFileId": 41,
        "latestFiles": [{"id": 41, "modId": 17, "gameId": 432, "displayName": "A",
                         "fileName": "a.jar", "fileLength": 3, "isAvailable": true,
                         "gameVersions": ["1.21.11"], "releaseType": 2}],
        "latestFilesIndexes": [
            {"gameVersion": "1.21.11", "fileId": 41, "releaseType": 2, "modLoader": 4},
            {"gameVersion": "1.20.1", "fileId": 37, "releaseType": 1}
        ]
    }"#,
    )
    .unwrap();
    assert_eq!(project.main_file_id, Some(41));
    assert_eq!(project.latest_files[0].id, 41);
    assert_eq!(project.latest_files_indexes[0].mod_loader, Some(4));
    assert_eq!(
        project.latest_files_indexes[0].release_type,
        FileReleaseType::Beta
    );
    assert_eq!(project.latest_files_indexes[1].mod_loader, None);
    assert_eq!(project.latest_files_indexes[1].file_id, 37);
}

#[test]
fn projects_without_latest_file_metadata_have_empty_lists() {
    let project: Mod = serde_json::from_str(
        r#"{
        "id": 17, "gameId": 432, "name": "Example", "slug": "example",
        "summary": "Example content", "links": {}
    }"#,
    )
    .unwrap();
    assert_eq!(project.main_file_id, None);
    assert!(project.latest_files.is_empty());
    assert!(project.latest_files_indexes.is_empty());
}
