// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn local_curseforge_matching_checks_the_client_file_size_and_hash() {
    let sha1 = "a9993e364706816aba3e25717850c26c9cd0d89d";
    let mut file = File {
        id: 2,
        mod_id: 1,
        game_id: MINECRAFT_GAME_ID,
        display_name: "Pack".into(),
        file_name: "pack.zip".into(),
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
        hashes: vec![FileHash {
            algo: FileHash::SHA1,
            value: sha1.to_uppercase(),
        }],
    };
    assert!(forge_match(&file, sha1, 3));
    assert!(!forge_match(&file, sha1, 4));
    assert!(!forge_match(&file, "different", 3));
    file.is_server_pack = Some(true);
    assert!(!forge_match(&file, sha1, 3));
}

#[test]
fn link_persists_verified_archive_digest_and_the_option_choices() {
    let found = ArchiveMatch {
        project: ProjectRef::new(Platform::Modrinth, "project"),
        version: VersionRef::new(Platform::Modrinth, "v1"),
        label: "Release".into(),
        file_name: "pack.mrpack".into(),
    };
    let sha1 = "a".repeat(40);
    let options = BTreeSet::from(["mods/optional.jar".into()]);
    let link = found.into_link(sha1.clone(), options.clone()).unwrap();
    assert_eq!(link.archive_sha1, sha1);
    assert_eq!(link.options, options);
}
