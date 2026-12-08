// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn version_pages_exclude_server_packs_and_preserve_known_channels() {
    let items = client_versions(vec![
        file(1, Some(FileReleaseType::Release), None),
        file(2, Some(FileReleaseType::Beta), Some(false)),
        file(3, Some(FileReleaseType::Alpha), None),
        file(4, Some(FileReleaseType::Release), Some(true)),
        file(5, Some(FileReleaseType::Unknown(99)), None),
        file(6, None, None),
    ]);
    let channels: Vec<_> = items
        .iter()
        .map(|version| (version.id.as_str(), version.channel))
        .collect();
    assert_eq!(
        channels,
        [
            ("1", Some(ReleaseChannel::Release)),
            ("2", Some(ReleaseChannel::Beta)),
            ("3", Some(ReleaseChannel::Alpha)),
            ("5", None),
            ("6", None),
        ]
    );
}

fn file(id: u32, release_type: Option<FileReleaseType>, is_server_pack: Option<bool>) -> File {
    File {
        id,
        mod_id: 1234,
        game_id: 432,
        display_name: "Example".into(),
        file_name: "example.zip".into(),
        file_length: 3,
        download_url: None,
        is_available: true,
        game_versions: vec!["1.21.1".into()],
        file_date: None,
        file_fingerprint: None,
        release_type,
        download_count: None,
        is_server_pack,
        server_pack_file_id: None,
        sortable_game_versions: Vec::new(),
        dependencies: Vec::new(),
        hashes: Vec::new(),
    }
}
