// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, sync::mpsc};

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use axlauncher_storage::GameLayout;

use super::*;

#[test]
fn a_missing_file_defaults_but_missing_and_unknown_schemas_refuse_writes() {
    let root = tempfile::tempdir().unwrap();
    let game = tree(root.path());
    let directory = game.versions().join("version");
    fs::create_dir_all(&directory).unwrap();
    assert!(read(&directory).unwrap().isolated());
    let path = ManagedFile::MinecraftInstanceSettings.path(&directory);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    for (original, expected) in [
        (r#"{"isolated":false}"#, None),
        (r#"{"schema_version":7}"#, Some(7)),
    ] {
        fs::write(&path, original).unwrap();
        assert!(
            matches!(read(&directory), Err(SidecarError::UnsupportedSchema { found }) if found == expected)
        );
        assert!(
            matches!(change(&game, &directory, SettingChange::Isolation(true)), Err(SidecarError::UnsupportedSchema { found }) if found == expected)
        );
        assert!(record_playtime(&game, &directory, Duration::ZERO).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
}

#[test]
fn linked_settings_keep_the_pack_lock_and_refuse_shared_isolation() {
    let root = tempfile::tempdir().unwrap();
    let game = tree(root.path());
    let directory = game.versions().join("version");
    let link = PackLink {
        project: ProjectRef::new(Platform::CurseForge, 12),
        version: VersionRef::new(Platform::CurseForge, 34),
        version_label: "1.0".into(),
        file_name: "example.zip".into(),
        archive_sha1: "a".repeat(40),
        options: BTreeSet::new(),
    };
    let lock = PackLock::default();
    set_staged_pack(&directory, &link, &lock).unwrap();
    assert!(matches!(
        change(&game, &directory, SettingChange::Isolation(false)),
        Err(SidecarError::Linked)
    ));
    record_playtime(&game, &directory, Duration::from_secs(10)).unwrap();
    let settings = read(&directory).unwrap();
    assert!(settings.isolated());
    assert_eq!(settings.pack(), Some(&link));
    assert_eq!(settings.playtime().total_seconds, 10);
    assert_eq!(read_pack_lock(&directory).unwrap(), Some(lock));
}

#[test]
fn updating_playtime_waits_for_the_settings_writer() {
    let root = tempfile::tempdir().unwrap();
    let game = tree(root.path());
    let directory = game.versions().join("version");
    fs::create_dir_all(&directory).unwrap();
    let writer = lock_settings(&game, &directory).unwrap();
    let (started, ready) = mpsc::channel();
    let (completed, updated) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            started.send(()).unwrap();
            completed
                .send(record_playtime(&game, &directory, Duration::from_secs(2)))
                .unwrap();
        });
        ready.recv().unwrap();
        let waiting = updated.recv_timeout(Duration::from_millis(100));
        write(
            &directory,
            &Settings {
                isolated: false,
                ..Settings::default()
            },
        )
        .unwrap();
        drop(writer);
        assert!(matches!(waiting, Err(mpsc::RecvTimeoutError::Timeout)));
        updated
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
    });
    let settings = read(&directory).unwrap();
    assert!(!settings.isolated());
    assert_eq!(settings.playtime().total_seconds, 2);
}

fn tree(root: &Path) -> GameDir {
    GameDir::new(
        root,
        GameLayout::Minecraft {
            launcher_cache: root.to_owned(),
        },
    )
}
