// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::FileRecord;

use super::*;

const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const OTHER: &str = "0000000000000000000000000000000000000001";
const SHA512: &str = "DDAF35A193617ABACC417349AE20413112E6FA4E89A97EA20A9EEEE64B55D39A\
2192992A274FC1A836BA3C23A3FEEBBD454D4423643CE80E2A9AC94FA54CA49F";
const CDN: &str = "https://cdn.modrinth.com/data/project/versions/version/a.jar";

fn matched(sha1: &str, sha512: Option<&str>, url: Option<&str>) -> CatalogMatch {
    CatalogMatch {
        project: ProjectRef::new(Platform::Modrinth, "project"),
        version: VersionRef::new(Platform::Modrinth, "version"),
        file: Some(FileRecord {
            sha1: sha1.parse().unwrap(),
            sha512: sha512.map(str::to_owned),
            url: url.map(str::to_owned),
        }),
    }
}

fn sha1() -> Sha1 {
    SHA1.parse().unwrap()
}

#[test]
fn a_cached_modrinth_file_becomes_a_manifest_entry() {
    let listed = modrinth_file(&matched(SHA1, Some(SHA512), Some(CDN)), &sha1()).unwrap();
    assert_eq!(listed.sha1, SHA1);
    assert_eq!(listed.sha512, SHA512.to_ascii_lowercase());
    assert_eq!(listed.downloads, [Url::parse(CDN).unwrap()]);
}

#[test]
fn an_entry_needs_the_same_digest_both_digests_and_a_modrinth_host() {
    let cases = [
        matched(OTHER, Some(SHA512), Some(CDN)),
        matched(SHA1, None, Some(CDN)),
        matched(SHA1, Some("abc"), Some(CDN)),
        matched(SHA1, Some(SHA512), None),
        matched(SHA1, Some(SHA512), Some("https://example.com/a.jar")),
    ];
    for case in cases {
        assert!(modrinth_file(&case, &sha1()).is_none(), "{case:?}");
    }
    let without_file = CatalogMatch {
        file: None,
        ..matched(SHA1, Some(SHA512), Some(CDN))
    };
    assert!(modrinth_file(&without_file, &sha1()).is_none());
}
