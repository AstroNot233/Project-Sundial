// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::DirectoryDocument;
use std::fs;

use axlauncher_storage::DataPath;

use super::*;

#[test]
fn the_upgraded_copy_keeps_worlds_and_settings_and_publishes_a_new_identity() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let profiles = data.path(DataPath::Profiles);
    let source = super::super::create(profiles, "Survival", Game::new("1.20.1")).unwrap();
    fs::create_dir_all(source.join("saves/Survival")).unwrap();
    fs::write(source.join("saves/Survival/level.dat"), b"world").unwrap();
    fs::write(source.join("options.txt"), b"options").unwrap();
    fs::create_dir(source.join("mods")).unwrap();
    fs::write(source.join("mods/old.jar"), b"mod").unwrap();
    fs::write(
        ManagedFile::InstanceContentCache.path(&source),
        b"old cache",
    )
    .unwrap();
    let marker = seed_profile_accent(&source);
    let original = read(&source).unwrap().unwrap();

    let staged = StagedProfile::new(profiles).unwrap();
    let (profile, _) = staged
        .copy_for_upgrade(
            &data,
            &source,
            &original,
            "Upgraded".into(),
            Game::new("1.21.1"),
        )
        .unwrap();
    staged.disable_upgrade_mod("mods/old.jar").unwrap();
    assert_eq!(super::super::discover(profiles).instances.len(), 1);
    let upgraded = staged.publish_installed(profile, "1.21.1", None).unwrap();

    let profile = read(&upgraded).unwrap().unwrap();
    assert_ne!(profile.id(), original.id());
    assert_eq!(profile.game().unwrap().effective_version(), Some("1.21.1"));
    assert_profile_accent(&upgraded);
    assert_eq!(
        fs::read(upgraded.join("saves/Survival/level.dat")).unwrap(),
        b"world"
    );
    assert_eq!(fs::read(upgraded.join("options.txt")).unwrap(), b"options");
    assert_eq!(
        fs::read(upgraded.join("mods/old.jar.disabled")).unwrap(),
        b"mod"
    );
    assert!(!ManagedFile::InstanceContentCache.path(&upgraded).exists());
    assert_eq!(
        fs::read(DirectoryDocument::Profile.path(&source)).unwrap(),
        marker
    );
    assert_eq!(fs::read(source.join("mods/old.jar")).unwrap(), b"mod");
}

#[test]
fn a_stale_profile_cannot_be_copied_from_a_preview() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let profiles = data.path(DataPath::Profiles);
    let source = super::super::create(profiles, "Original", Game::new("1.20.1")).unwrap();
    let original = read(&source).unwrap().unwrap();
    super::super::rename_if_current(&source, original.id(), "Original", "Edited", || true).unwrap();
    let staged = StagedProfile::new(profiles).unwrap();
    assert!(
        staged
            .copy_for_upgrade(
                &data,
                &source,
                &original,
                "Upgraded".into(),
                Game::new("1.21.1")
            )
            .is_err()
    );
    assert_eq!(super::super::discover(profiles).instances.len(), 1);
}

#[cfg(unix)]
#[test]
fn staging_rejects_links_instead_of_copying_external_data() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let profiles = data.path(DataPath::Profiles);
    let source = super::super::create(profiles, "Original", Game::new("1.20.1")).unwrap();
    let external = root.path().join("external.txt");
    fs::write(&external, b"external").unwrap();
    std::os::unix::fs::symlink(&external, source.join("external.txt")).unwrap();
    let original = read(&source).unwrap().unwrap();
    let staged = StagedProfile::new(profiles).unwrap();
    assert!(
        staged
            .copy_for_upgrade(
                &data,
                &source,
                &original,
                "Upgraded".into(),
                Game::new("1.21.1")
            )
            .is_err()
    );
    assert!(!staged.directory().join("external.txt").exists());
    assert_eq!(fs::read(external).unwrap(), b"external");
}

#[test]
fn a_replacement_collision_keeps_both_staged_mods() {
    let root = tempfile::tempdir().unwrap();
    let staged = StagedProfile::new(root.path()).unwrap();
    fs::create_dir(staged.directory().join("mods")).unwrap();
    fs::write(staged.directory().join("mods/old.jar"), b"old").unwrap();
    fs::write(staged.directory().join("mods/current.jar"), b"current").unwrap();
    let download = staged.stage_upgrade_download().unwrap();
    let new = download.path().join("current.jar");
    fs::write(&new, b"download").unwrap();

    assert!(
        staged
            .replace_upgrade_mod("mods/old.jar", "CURRENT.jar", &new)
            .is_err_and(|error| matches!(error, ContentFileError::TargetExists))
    );
    assert!(staged.upgrade_mod_path("mods/../old.jar").is_err());
    assert_eq!(
        fs::read(staged.directory().join("mods/old.jar")).unwrap(),
        b"old"
    );
    assert_eq!(
        fs::read(staged.directory().join("mods/current.jar")).unwrap(),
        b"current"
    );
}

#[test]
fn in_place_upgrade_keeps_the_identity_and_publishes_an_independent_backup() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let profiles = data.path(DataPath::Profiles);
    let source = super::super::create(profiles, "Survival", Game::new("1.20.1")).unwrap();
    let original = read(&source).unwrap().unwrap();
    fs::write(source.join("options.txt"), b"old options").unwrap();

    let staged = StagedProfile::new(profiles).unwrap();
    let (profile, snapshot) = staged
        .copy_for_upgrade(
            &data,
            &source,
            &original,
            "Survival (upgraded)".into(),
            Game::new("1.21.1"),
        )
        .unwrap();
    seed_profile_accent(&source);
    fs::write(staged.directory().join("options.txt"), b"new options").unwrap();
    let backup_path = staged
        .publish_upgrade_in_place(snapshot, profile, "1.21.1", "Survival (backup)".into())
        .unwrap();

    let upgraded = read(&source).unwrap().unwrap();
    let backup = read(&backup_path).unwrap().unwrap();
    assert_eq!(upgraded.id(), original.id());
    assert_eq!(upgraded.instance.name, "Survival");
    assert_eq!(backup.instance.name, "Survival (backup)");
    assert_ne!(backup.id(), original.id());
    assert_eq!(upgraded.game().unwrap().effective_version(), Some("1.21.1"));
    assert_eq!(backup.game(), original.game());
    for directory in [&source, &backup_path] {
        assert_profile_accent(directory);
    }
    assert_eq!(
        fs::read(source.join("options.txt")).unwrap(),
        b"new options"
    );
    assert_eq!(
        fs::read(backup_path.join("options.txt")).unwrap(),
        b"old options"
    );
    assert_eq!(super::super::discover(profiles).instances.len(), 2);
}

#[cfg(unix)]
#[test]
fn upgraded_copy_preserves_script_access_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let profiles = data.path(DataPath::Profiles);
    let source = super::super::create(profiles, "Original", Game::new("1.20.1")).unwrap();
    let script = source.join("launch.sh");
    fs::write(&script, b"#!/bin/sh\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let original = read(&source).unwrap().unwrap();
    let staged = StagedProfile::new(profiles).unwrap();
    let (profile, _) = staged
        .copy_for_upgrade(
            &data,
            &source,
            &original,
            "Upgraded".into(),
            Game::new("1.21.1"),
        )
        .unwrap();
    let upgraded = staged.publish_installed(profile, "1.21.1", None).unwrap();
    let mode = fs::metadata(upgraded.join("launch.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}

fn seed_profile_accent(directory: &Path) -> Vec<u8> {
    let marker = DirectoryDocument::Profile.path(directory);
    let mut document: serde_json::Value =
        serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    document["instance"]["accent"] = serde_json::json!("green");
    let bytes = serde_json::to_vec(&document).unwrap();
    fs::write(&marker, &bytes).unwrap();
    bytes
}

fn assert_profile_accent(directory: &Path) {
    let marker = fs::read(DirectoryDocument::Profile.path(directory)).unwrap();
    let persisted: serde_json::Value = serde_json::from_slice(&marker).unwrap();
    assert_eq!(persisted["instance"]["accent"], "green");
}

#[test]
fn in_place_upgrade_rolls_back_if_a_save_changes_during_preparation() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let profiles = data.path(DataPath::Profiles);
    let source = super::super::create(profiles, "Original", Game::new("1.20.1")).unwrap();
    let original = read(&source).unwrap().unwrap();
    let marker = fs::read(DirectoryDocument::Profile.path(&source)).unwrap();
    fs::write(source.join("options.txt"), b"original").unwrap();
    let staged = StagedProfile::new(profiles).unwrap();
    let (profile, snapshot) = staged
        .copy_for_upgrade(
            &data,
            &source,
            &original,
            "Upgraded".into(),
            Game::new("1.21.1"),
        )
        .unwrap();
    fs::write(source.join("options.txt"), b"external edit").unwrap();

    assert!(
        staged
            .publish_upgrade_in_place(snapshot, profile, "1.21.1", "Backup".into())
            .is_err()
    );
    assert_eq!(
        fs::read(DirectoryDocument::Profile.path(&source)).unwrap(),
        marker
    );
    assert_eq!(
        fs::read(source.join("options.txt")).unwrap(),
        b"external edit"
    );
    assert_eq!(super::super::discover(profiles).instances.len(), 1);
}
