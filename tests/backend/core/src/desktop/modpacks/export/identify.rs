// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_spi::modrinth::{VersionFile, VersionHashes, VersionType};

use super::*;

const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const OTHER: &str = "0000000000000000000000000000000000000001";
const SHA512: &str = "DDAF35A193617ABACC417349AE20413112E6FA4E89A97EA20A9EEEE64B55D39A\
2192992A274FC1A836BA3C23A3FEEBBD454D4423643CE80E2A9AC94FA54CA49F";

fn file(sha1: &str, url: &str) -> VersionFile {
    VersionFile {
        filename: "a.jar".into(),
        url: url.into(),
        size: 3,
        primary: true,
        file_type: None,
        hashes: VersionHashes {
            sha1: Some(sha1.into()),
            sha512: Some(SHA512.into()),
        },
    }
}

fn version(files: Vec<VersionFile>) -> Version {
    Version {
        id: "version".into(),
        project_id: "project".into(),
        name: "1.0".into(),
        version_number: "1.0".into(),
        version_type: VersionType::Release,
        date_published: "2026-01-01T00:00:00Z".into(),
        game_versions: vec!["1.21.1".into()],
        loaders: vec!["fabric".into()],
        files,
        changelog: None,
        changelog_url: None,
        author_id: None,
        status: None,
        featured: None,
        downloads: None,
        dependencies: Vec::new(),
    }
}

#[test]
fn a_modrinth_entry_takes_the_cdn_file_whose_digest_matches() {
    let cdn = "https://cdn.modrinth.com/data/project/versions/version/a.jar";
    let versions = [version(vec![
        file(
            OTHER,
            "https://cdn.modrinth.com/data/project/versions/version/b.jar",
        ),
        file(SHA1, cdn),
    ])];
    let listed = modrinth_file(&versions, &SHA1.parse().unwrap()).unwrap();
    assert_eq!(listed.sha1, SHA1);
    assert_eq!(listed.sha512, SHA512.to_ascii_lowercase());
    assert_eq!(listed.downloads, [Url::parse(cdn).unwrap()]);
}

#[test]
fn a_file_outside_the_modrinth_hosts_is_not_listed() {
    let versions = [version(vec![file(SHA1, "https://example.com/a.jar")])];
    assert!(modrinth_file(&versions, &SHA1.parse().unwrap()).is_none());
}

#[test]
fn a_selection_without_modrinth_identities_reads_no_catalog() {
    let identities = [
        None,
        Some(Identity {
            sha1: SHA1.parse().unwrap(),
            modrinth: None,
            curseforge: Some(CurseForgeIds {
                project: 1,
                file: 2,
            }),
        }),
    ];
    let files = modrinth_files(&identities, &Cancellation::default()).unwrap();
    assert!(files.is_empty());
}
