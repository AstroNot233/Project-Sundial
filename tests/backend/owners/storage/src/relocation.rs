// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::sync::atomic::AtomicBool;

#[test]
fn same_volume_relocation_renames_the_workspace() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let destination = root.path().join("destination");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("settings.json"), b"settings").unwrap();
    let result = relocate_tree(&source, &destination, |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(result, RelocationOutcome::Renamed);
    assert!(!source.exists());
    assert_eq!(
        fs::read(destination.join("settings.json")).unwrap(),
        b"settings"
    );
}

#[test]
fn staged_copy_skips_locks_and_preserves_restored_profile_saves() {
    let root = tempfile::tempdir().unwrap();
    let source_parent = root.path().join("source volume");
    let target_parent = root.path().join("target volume");
    let source = source_parent.join("workspace");
    let target = target_parent.join("workspace");
    let profile = source.join("profiles/Survival.lock");
    let profile_lock = source
        .join("profiles")
        .join(format!(".profile-lock-{}", "a".repeat(64)));
    fs::create_dir_all(profile.join(".staging-mod")).unwrap();
    fs::create_dir(source.join("meta")).unwrap();
    fs::create_dir_all(&target_parent).unwrap();
    fs::write(source.join("profile.json"), b"profile").unwrap();
    fs::write(&profile_lock, b"lock").unwrap();
    fs::write(source.join("meta/.install.lock"), b"lock").unwrap();
    fs::write(profile.join(".staging-mod/save.lock"), b"save").unwrap();
    let restoring = source.join("profiles/Restoring");
    let save = Path::new("saves/Survival/level.dat");
    fs::create_dir_all(restoring.join(save).parent().unwrap()).unwrap();
    fs::write(restoring.join(save), b"world data").unwrap();
    fs::write(
        crate::DirectoryDocument::Profile.path(&restoring),
        b"profile",
    )
    .unwrap();
    let (staging, staged_instance) = crate::stage_instance(&source.join("profiles")).unwrap();
    fs::write(staged_instance.join("unpublished.jar"), b"partial download").unwrap();
    let staging = staging.keep();
    let (holding, lock) = crate::reserve_instance_move(&restoring).unwrap();
    crate::move_instance_folder(&restoring, &holding).unwrap();
    drop(lock);
    let result =
        relocate_across_volumes(&source, &target, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(result, RelocationOutcome::Copied);
    assert_eq!(fs::read(target.join("profile.json")).unwrap(), b"profile");
    let lock = profile_lock.strip_prefix(&source).unwrap();
    assert!(!target.join(lock).exists());
    assert!(!target.join("meta/.install.lock").exists());
    assert!(!target.join(staging.strip_prefix(&source).unwrap()).exists());
    let data = DataDir::isolated(root.path().join("data")).unwrap();
    crate::write_atomic(&data.document(Document::Locations), b"{}").unwrap();
    cleanup_relocated_tree(&data, &source, &target).unwrap();
    assert!(!source.exists());
    let restored = target.join(holding.strip_prefix(&source).unwrap());
    assert_eq!(fs::read(restored.join(save)).unwrap(), b"world data");
    assert_eq!(
        fs::read(target.join("profiles/Survival.lock/.staging-mod/save.lock")).unwrap(),
        b"save"
    );
}

#[test]
fn relocation_waits_for_an_active_folder_move_without_discarding_its_saves() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let target = root.path().join("target");
    let original = source.join("profiles/Original");
    fs::create_dir_all(&original).unwrap();
    fs::write(original.join("level.dat"), b"world data").unwrap();
    let (holding, lock) = crate::reserve_instance_move(&original).unwrap();
    crate::move_instance_folder(&original, &holding).unwrap();
    let cancel = AtomicBool::default();
    let error = relocate_across_volumes(&source, &target, &mut |_| {}, &cancel).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ResourceBusy);
    assert!(!target.exists());
    assert_eq!(fs::read(holding.join("level.dat")).unwrap(), b"world data");
    drop(lock);
    relocate_across_volumes(&source, &target, &mut |_| {}, &cancel).unwrap();
    let copied = target.join(holding.strip_prefix(&source).unwrap());
    assert_eq!(fs::read(copied.join("level.dat")).unwrap(), b"world data");
}

#[cfg(unix)]
#[test]
fn staged_copy_keeps_a_relative_symlink_that_stays_inside_the_workspace() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let source_parent = root.path().join("source");
    let target_parent = root.path().join("target");
    let source = source_parent.join("workspace");
    fs::create_dir_all(source.join("runtime/bin")).unwrap();
    fs::create_dir_all(&target_parent).unwrap();
    fs::write(source.join("runtime/bin/java"), b"java").unwrap();
    symlink("bin/java", source.join("runtime/java")).unwrap();
    let target = target_parent.join("workspace");
    relocate_across_volumes(&source, &target, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(
        fs::read_link(target.join("runtime/java")).unwrap(),
        Path::new("bin/java")
    );
}

#[test]
fn removal_is_safe_to_retry_after_the_workspace_was_already_deleted() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    fs::create_dir(&workspace).unwrap();
    remove_relocated_tree(&workspace).unwrap();
    remove_relocated_tree(&workspace).unwrap();
    assert!(!workspace.exists());
}

#[test]
fn cleanup_keeps_source_files_that_changed_after_publication() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path().join("data")).unwrap();
    let source = root.path().join("source");
    let target = root.path().join("target");
    fs::create_dir(&source).unwrap();
    let save = source.join("save.dat");
    fs::write(&save, b"before").unwrap();
    let locations = data.document(crate::Document::Locations);
    crate::write_atomic(&locations, b"{}").unwrap();
    relocate_across_volumes(&source, &target, &mut |_| {}, &AtomicBool::default()).unwrap();
    fs::write(&save, b"newest").unwrap();
    assert!(cleanup_relocated_tree(&data, &source, &target).is_err());
    assert_eq!(fs::read(&save).unwrap(), b"newest");
    assert_eq!(fs::read(target.join("save.dat")).unwrap(), b"before");
    assert!(relocate_tree(&source, &target, |_| {}, &AtomicBool::default()).is_err());
}

#[test]
fn cleanup_keeps_a_restored_profile_missing_from_the_published_copy() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path().join("data")).unwrap();
    let source = root.path().join("source");
    let target = root.path().join("target");
    let profiles = source.join("profiles");
    fs::create_dir_all(&profiles).unwrap();
    crate::write_atomic(&data.document(Document::Locations), b"{}").unwrap();
    relocate_across_volumes(&source, &target, &mut |_| {}, &AtomicBool::default()).unwrap();

    let restored = profiles.join(".staging-restored/saves/Survival");
    fs::create_dir_all(&restored).unwrap();
    let save = restored.join("level.dat");
    fs::write(&save, b"world data").unwrap();
    assert!(cleanup_relocated_tree(&data, &source, &target).is_err());
    assert_eq!(fs::read(&save).unwrap(), b"world data");
}

#[test]
fn an_escaping_symlink_is_rejected_before_copying() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        fs::create_dir(&source).unwrap();
        symlink("../../outside", source.join("escape")).unwrap();
        let error =
            scan::Snapshot::read(&source, &mut |_| {}, &AtomicBool::new(false)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }
}

#[test]
fn cancellation_removes_the_private_staging_directory() {
    let root = tempfile::tempdir().unwrap();
    let source_parent = root.path().join("source");
    let target_parent = root.path().join("target");
    let source = source_parent.join("workspace");
    fs::create_dir_all(&source).unwrap();
    fs::create_dir_all(&target_parent).unwrap();
    fs::write(source.join("large.bin"), vec![1; 200_000]).unwrap();
    let cancel = AtomicBool::new(false);
    let error = relocate_across_volumes(
        &source,
        &target_parent.join("workspace"),
        &mut |sample| {
            if sample.phase == RelocationPhase::Copying && sample.bytes_done > 0 {
                cancel.store(true, Ordering::Release);
            }
        },
        &cancel,
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(fs::read_dir(&target_parent).unwrap().count(), 0);
    assert!(source.is_dir());
}

#[test]
fn failed_verification_keeps_the_source_and_cleans_staging() {
    let root = tempfile::tempdir().unwrap();
    let source_parent = root.path().join("source");
    let target_parent = root.path().join("target");
    let source = source_parent.join("workspace");
    fs::create_dir_all(&source).unwrap();
    fs::create_dir_all(&target_parent).unwrap();
    fs::write(source.join("first"), vec![1; 200_000]).unwrap();
    fs::write(source.join("second"), b"before").unwrap();
    let error = relocate_across_volumes(
        &source,
        &target_parent.join("workspace"),
        &mut |sample| {
            if sample.phase == RelocationPhase::Copying
                && sample.files_done == 0
                && sample.bytes_done > 0
            {
                fs::write(source.join("second"), b"changed after scan").unwrap();
            }
        },
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Other);
    assert!(source.is_dir());
    assert_eq!(fs::read_dir(target_parent).unwrap().count(), 0);
}

#[test]
fn retry_removes_identifiable_staging_left_by_an_interrupted_process() {
    let root = tempfile::tempdir().unwrap();
    let parent = root.path().join("target");
    fs::create_dir(&parent).unwrap();
    let source = root.path().join("source/workspace");
    let target = parent.join("workspace");
    let prefix = checkpoint::MoveCheckpoint::new(&source, &target).staging_prefix();
    fs::create_dir(parent.join(format!("{prefix}leftover"))).unwrap();
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("file"), b"data").unwrap();
    relocate_across_volumes(
        &source,
        &parent.join("workspace"),
        &mut |_| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
}

#[cfg(windows)]
#[test]
fn a_destination_on_another_volume_uses_copy_and_retains_the_source_until_cleanup() {
    let Some(volume) = std::env::var_os("AXLAUNCHER_TEST_RELOCATION_VOLUME") else {
        return;
    };
    let source_root = tempfile::tempdir().unwrap();
    let target_root = tempfile::tempdir_in(volume).unwrap();
    let source = source_root.path().join("workspace");
    let target = target_root.path().join("workspace");
    let restored = Path::new("profiles/.staging-restored/saves/Survival");
    fs::create_dir_all(source.join(restored)).unwrap();
    let save = restored.join("level.dat");
    fs::write(source.join(&save), b"copy across volumes").unwrap();
    let relocated = relocate_tree(&source, &target, |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(relocated, RelocationOutcome::Copied);
    assert!(source.is_dir());
    assert_eq!(
        fs::read(source.join(&save)).unwrap(),
        b"copy across volumes"
    );
    let data = DataDir::isolated(source_root.path().join("data")).unwrap();
    crate::write_atomic(&data.document(crate::Document::Locations), b"{}").unwrap();
    cleanup_relocated_tree(&data, &source, &target).unwrap();
    finish_relocation_receipt(&source, &target).unwrap();
    assert!(!source.exists());
    assert_eq!(
        fs::read(target.join(&save)).unwrap(),
        b"copy across volumes"
    );
}

use std::io;
use std::sync::atomic::Ordering;
