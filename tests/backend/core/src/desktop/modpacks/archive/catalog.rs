// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_spi::modrinth::{VersionHashes, VersionType};

use super::*;

#[test]
fn modrinth_prefers_the_primary_archive_and_checks_both_ids() {
    let mut release = Version {
        id: "v1".into(),
        project_id: "pack".into(),
        name: "Example".into(),
        version_number: "1".into(),
        version_type: VersionType::Release,
        date_published: String::new(),
        game_versions: vec![],
        loaders: vec![],
        files: vec![
            file("client.jar", true),
            file("first.mrpack", false),
            file("primary.mrpack", true),
        ],
        changelog: None,
        changelog_url: None,
        author_id: None,
        status: None,
        featured: None,
        downloads: None,
        dependencies: vec![],
    };
    let mut pack = CatalogPack {
        provider: Provider::Modrinth,
        project_id: "pack".into(),
        version_id: "v1".into(),
        preselected: None,
    };
    assert_eq!(
        modrinth_archive(&pack, &release).unwrap().0.filename,
        "primary.mrpack"
    );
    release
        .files
        .iter_mut()
        .filter(|file| file.primary)
        .for_each(|file| file.hashes.sha1 = None);
    assert_eq!(
        modrinth_archive(&pack, &release).unwrap().0.filename,
        "first.mrpack"
    );
    pack.project_id = "different".into();
    assert!(modrinth_archive(&pack, &release).is_err());
    pack.project_id = "pack".into();
    pack.version_id = "v2".into();
    assert!(modrinth_archive(&pack, &release).is_err());
}

#[test]
fn curseforge_needs_an_available_client_file_from_the_selected_pack() {
    let mut file = File {
        id: 2,
        mod_id: 1,
        game_id: MINECRAFT_GAME_ID,
        display_name: "Example".into(),
        file_name: "example.zip".into(),
        file_length: 3,
        download_url: None,
        is_available: true,
        game_versions: vec![],
        file_date: None,
        file_fingerprint: None,
        release_type: None,
        download_count: None,
        is_server_pack: None,
        server_pack_file_id: None,
        sortable_game_versions: vec![],
        dependencies: vec![],
        hashes: vec![],
    };
    assert!(check_curseforge_file(&file, 1, 2).is_ok());
    assert!(check_curseforge_file(&file, 3, 2).is_err());
    file.is_server_pack = Some(true);
    assert!(check_curseforge_file(&file, 1, 2).is_err());
    file.is_server_pack = Some(false);
    file.is_available = false;
    assert!(check_curseforge_file(&file, 1, 2).is_err());
}

fn file(name: &str, primary: bool) -> VersionFile {
    VersionFile {
        filename: name.into(),
        url: format!("https://cdn.modrinth.com/data/pack/versions/v1/{name}"),
        size: 3,
        primary,
        file_type: None,
        hashes: VersionHashes {
            sha1: Some("a".repeat(40)),
            sha512: None,
        },
    }
}
