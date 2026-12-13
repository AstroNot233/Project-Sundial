// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The version files a Modrinth record keeps for pack export.

use super::*;

#[test]
fn a_version_record_keeps_every_hashed_file() {
    let sha1 = hash(7);
    let mut response = example_version("files", sha1.as_str(), "2026-01-01T00:00:00Z");
    if let Some(file) = response.files.first_mut() {
        file.hashes.sha512 = Some("AB".repeat(64));
    }
    response.files.push(VersionFile {
        filename: "unhashed.jar".into(),
        url: "https://example.invalid/unhashed.jar".into(),
        size: 1,
        primary: false,
        file_type: None,
        hashes: VersionHashes {
            sha1: None,
            sha512: None,
        },
    });
    let record = version(response).unwrap();
    assert_eq!(
        record.files,
        [FileRecord {
            sha1,
            sha512: Some("ab".repeat(64)),
            url: Some("https://example.invalid/test.jar".into()),
        }]
    );
}
