// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};

use super::*;

#[test]
fn a_release_channel_accepts_newer_stable_releases_for_another_game() {
    let mut newer = [None, None, None];
    remember(
        &mut newer,
        rank(ReleaseChannel::Beta),
        version("beta", ReleaseChannel::Beta, "1.21"),
    );
    remember(
        &mut newer,
        rank(ReleaseChannel::Release),
        version("stable", ReleaseChannel::Release, "1.21"),
    );
    remember(
        &mut newer,
        rank(ReleaseChannel::Release),
        version("earlier", ReleaseChannel::Release, "1.20.1"),
    );
    let matching = scan_page(
        &mut newer,
        vec![version("installed", ReleaseChannel::Release, "1.20.1")],
        Provider::Modrinth,
        &installed(),
    )
    .unwrap()
    .unwrap();
    let candidate = newer[matching].take().unwrap();
    assert_eq!(candidate.id, "stable");
    assert_eq!(candidate.game_versions, ["1.21"]);
    assert_eq!(
        newer[rank(ReleaseChannel::Beta)].as_ref().unwrap().id,
        "beta"
    );
}

#[test]
fn an_installed_version_from_another_project_cannot_end_the_search() {
    let mut newer = [None, None, None];
    let mut foreign = version("installed", ReleaseChannel::Alpha, "1.20.1");
    foreign.project_id = "other-project".into();
    assert_eq!(
        scan_page(&mut newer, vec![foreign], Provider::Modrinth, &installed()).unwrap(),
        None
    );
    assert!(newer.iter().all(Option::is_none));
}

fn version(id: &str, channel: ReleaseChannel, game: &str) -> VersionSummary {
    VersionSummary {
        id: id.into(),
        project_id: "pack".into(),
        number: id.into(),
        date: None,
        channel: Some(channel),
        game_versions: vec![game.into()],
        loaders: Vec::new(),
        files: Vec::new(),
    }
}

fn installed() -> PackLink {
    PackLink {
        project: ProjectRef::new(Platform::Modrinth, "pack"),
        version: VersionRef::new(Platform::Modrinth, "installed"),
        version_label: "1".into(),
        file_name: "test.mrpack".into(),
        archive_sha1: "a".repeat(40),
        options: std::collections::BTreeSet::new(),
    }
}
