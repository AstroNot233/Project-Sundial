// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::VersionRecord;
use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};

use super::*;

fn version(
    id: &str,
    game: &str,
    loader: &str,
    channel: Channel,
    date: i64,
    primary_file: bool,
) -> PublishedVersion {
    let file_name = "example.jar".to_owned();
    PublishedVersion {
        record: VersionRecord {
            reference: VersionRef::new(Platform::Modrinth, id),
            project: ProjectRef::new(Platform::Modrinth, "example"),
            label: id.to_owned(),
            channel,
            published_at: date,
            primary_sha1: None,
            file_name: primary_file.then(|| file_name.clone()),
            loaders: vec![loader.to_owned()],
            game_versions: vec![game.to_owned()],
            dependencies: Vec::new(),
            files: Vec::new(),
        },
        file_name,
        download: None,
    }
}

#[test]
fn version_selection_respects_channel_and_ranks_native_usable_releases_first() {
    let game = "1.21.1";
    let target = Target::new(
        vec!["quilt".into(), "fabric".into()],
        game.into(),
        Channel::Release,
    );
    let versions = [
        version("wrong-game", "1.21", "quilt", Channel::Release, 12, true),
        version("wrong-loader", game, "forge", Channel::Release, 12, true),
        version("fabric", game, "fabric", Channel::Release, 12, true),
        version("fileless", game, "quilt", Channel::Release, 11, false),
        version("older-beta", game, "quilt", Channel::Beta, 8, true),
        version("new-beta", game, "quilt", Channel::Beta, 9, true),
        version("newest-alpha", game, "quilt", Channel::Alpha, 10, true),
    ];
    for (policy, expected) in [
        (ChannelPolicy::Release, "fileless"),
        (ChannelPolicy::Beta, "new-beta"),
        (ChannelPolicy::Alpha, "new-beta"),
    ] {
        let selected = pick_version(&versions, &target, policy).unwrap();
        assert_eq!(selected.record.reference.id(), expected);
    }
    assert!(pick_version(&versions[..2], &target, ChannelPolicy::Alpha).is_none());
}
