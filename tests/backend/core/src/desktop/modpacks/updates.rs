// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};

use super::*;

#[test]
fn checks_publish_dates_across_pages_and_respects_the_installed_channel() {
    let mut releases = Releases::default();
    let installed = installed();
    releases
        .scan(
            vec![
                version("stable-old", ReleaseChannel::Release, 1),
                version("installed", ReleaseChannel::Release, 2),
            ],
            Provider::Modrinth,
            &installed,
        )
        .unwrap();
    releases
        .scan(
            vec![
                version("beta", ReleaseChannel::Beta, 6),
                version("stable-new", ReleaseChannel::Release, 5),
                version("stable-mid", ReleaseChannel::Release, 3),
            ],
            Provider::Modrinth,
            &installed,
        )
        .unwrap();
    assert_eq!(releases.newer().unwrap().unwrap().id, "stable-new");
}

#[test]
fn an_installed_version_from_another_project_cannot_end_the_search() {
    let mut releases = Releases::default();
    let mut foreign = version("installed", ReleaseChannel::Alpha, 2);
    foreign.project_id = "other-project".into();
    releases
        .scan(vec![foreign], Provider::Modrinth, &installed())
        .unwrap();
    assert!(releases.newer().is_err());
}

fn version(id: &str, channel: ReleaseChannel, day: u8) -> VersionSummary {
    use axlauncher_spi::modrinth::{VersionFile, VersionHashes};
    VersionSummary {
        id: id.into(),
        project_id: "pack".into(),
        number: id.into(),
        date: Some(format!("2026-01-{day:02}T10:00:00Z")),
        channel: Some(channel),
        game_versions: vec!["1.21".into()],
        loaders: Vec::new(),
        external_downloads: Vec::new(),
        files: vec![crate::desktop::content_catalog::VersionFile::modrinth(
            VersionFile {
                url: "https://cdn.modrinth.com/data/pack/versions/v1/test.mrpack".into(),
                filename: "test.mrpack".into(),
                size: 3,
                primary: true,
                file_type: None,
                hashes: VersionHashes {
                    sha1: Some("a".repeat(40)),
                    sha512: None,
                },
            },
        )],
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

#[test]
fn a_check_never_queues_behind_the_system_lane() {
    use axlauncher_state::profile;
    use axlauncher_storage::{DataDir, DataPath};

    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let profiles = data.path(DataPath::Profiles);
    profile::create(profiles, "Unlinked", profile::Game::new("1.21.11")).unwrap();
    let entry = profile::discover(profiles).instances.remove(0);
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let busy = EventEnvelope::new(
        EventScope::System,
        EventOrigin::User,
        Check(ContentInstance::new(&entry)),
    );
    let options = CallbackOptions::new("busy-system", 0, Duration::from_secs(60));
    let _busy = events.query(busy, options, |_| {
        std::future::pending::<Result<(), ModpackInstallError>>()
    });
    let reply = check(&events, data.into(), ContentInstance::new(&entry));
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = futures::executor::block_on(reply);
        sent.send(matches!(result, Err(ModpackInstallError::Preparation(_))))
    });
    assert!(received.recv_timeout(Duration::from_secs(10)).unwrap());
}
