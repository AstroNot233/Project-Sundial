// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use axlauncher_domain::pack::{LockedFile, PackLink, PackPath};
use axlauncher_storage::{DataDir, DataPath};

use super::*;
use crate::profile::{Game, ProfileFolderName, StagedProfile, discover};

#[test]
fn named_publication_moves_the_link_and_lock_together() {
    let root = tempfile::tempdir().unwrap();
    let staged = StagedProfile::new(root.path()).unwrap();
    let profile = linked_profile();
    let lock = pack_lock();
    let folder = ProfileFolderName::new("Pack folder").unwrap();
    assert!(
        staged
            .publish_named(profile.clone(), "1.21.1", &folder, None)
            .is_err()
    );
    assert!(discover(root.path()).instances.is_empty());

    let directory = staged
        .publish_named(profile.clone(), "1.21.1", &folder, Some(&lock))
        .unwrap();
    assert_eq!(read(&directory).unwrap().unwrap().pack(), profile.pack());
    assert_eq!(read_pack_lock(&directory).unwrap(), Some(lock));
}

#[test]
fn unlink_checks_identity_and_cancellation_before_removal() {
    let root = tempfile::tempdir().unwrap();
    let staged = StagedProfile::new(root.path()).unwrap();
    let file = staged.directory().join("options.txt");
    fs::write(file, b"user data").unwrap();
    let profile = linked_profile();
    let lock = pack_lock();
    let directory = staged
        .publish_installed(profile.clone(), "1.21.1", Some(&lock))
        .unwrap();
    assert!(matches!(
        unlink_pack(&directory, "different", || true),
        Err(ProfileUpdateError::ChangedProfile(_))
    ));
    assert!(matches!(
        unlink_pack(&directory, profile.id(), || false),
        Err(ProfileUpdateError::Cancelled)
    ));
    assert_eq!(read_pack_lock(&directory).unwrap(), Some(lock));

    assert!(
        unlink_pack(&directory, profile.id(), || true)
            .unwrap()
            .pack()
            .is_none()
    );
    assert!(read(&directory).unwrap().unwrap().pack().is_none());
    assert_eq!(read_pack_lock(&directory).unwrap(), None);
    assert!(!ManagedFile::InstancePackLock.path(&directory).exists());
    assert_eq!(
        fs::read(directory.join("options.txt")).unwrap(),
        b"user data"
    );
}

#[test]
fn an_orphaned_lock_is_ignored() {
    let root = tempfile::tempdir().unwrap();
    let staged = StagedProfile::new(root.path()).unwrap();
    let profile = Profile::new("Unlinked", Some(Game::new("1.21.1")));
    let directory = staged.publish_installed(profile, "1.21.1", None).unwrap();
    fs::write(
        ManagedFile::InstancePackLock.path(&directory),
        b"unreadable lock",
    )
    .unwrap();
    assert_eq!(read_pack_lock(&directory).unwrap(), None);
}

#[test]
fn a_game_upgrade_copy_excludes_pack_ownership() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let profiles = data.path(DataPath::Profiles);
    let profile = linked_profile();
    let lock = pack_lock();
    let original = StagedProfile::new(profiles)
        .unwrap()
        .publish_installed(profile, "1.21.1", Some(&lock))
        .unwrap();
    let profile = read(&original).unwrap().unwrap();
    let stage = StagedProfile::new(profiles).unwrap();
    let (copy, snapshot) = stage
        .copy_for_upgrade(
            &data,
            &original,
            &profile,
            "Pack".into(),
            Game::new("1.21.11"),
        )
        .unwrap();
    assert!(copy.pack().is_none());
    assert!(
        !ManagedFile::InstancePackLock
            .path(stage.directory())
            .exists()
    );

    let backup = stage
        .publish_upgrade_in_place(snapshot, copy, "1.21.11", "Backup".into())
        .unwrap();
    assert_eq!(read_pack_lock(&original).unwrap(), None);
    assert_eq!(read(&backup).unwrap().unwrap().pack(), profile.pack());
    assert_eq!(read_pack_lock(&backup).unwrap(), Some(lock));
}

fn linked_profile() -> Profile {
    Profile::new("Pack", Some(Game::new("1.21.1"))).with_pack(PackLink {
        project: ProjectRef::new(Platform::Modrinth, "project"),
        version: VersionRef::new(Platform::Modrinth, "release"),
        version_label: "1.0".into(),
        file_name: "pack.mrpack".into(),
        archive_sha1: "b".repeat(40),
        options: BTreeSet::from(["mods/example.jar".into()]),
    })
}

fn pack_lock() -> PackLock {
    PackLock {
        files: BTreeMap::from([(
            PackPath::parse("options.txt").unwrap(),
            LockedFile {
                sha1: "a".repeat(40),
                size: 9,
                origin: None,
                option: None,
                preserved: true,
            },
        )]),
    }
}
