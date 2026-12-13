// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn private_edits_move_replaced_and_displaced_files_without_clobbering_targets() {
    let root = tempfile::tempdir().unwrap();
    let stage = root.path().join("stage");
    fs::create_dir(&stage).unwrap();
    let files = InstanceFiles::new(&stage);
    let incoming = root.path().join("verified.jar");
    fs::write(&incoming, b"before").unwrap();
    files.install("mods/old.jar.disabled", &incoming).unwrap();
    files.install("mods/user.jar", &incoming).unwrap();
    fs::write(&incoming, b"after").unwrap();
    assert!(
        files
            .replace("mods/old.jar.disabled", "mods/user.jar", &incoming)
            .is_err()
    );
    assert_eq!(fs::read(stage.join("mods/user.jar")).unwrap(), b"before");
    files
        .replace("mods/old.jar.disabled", "mods/new.jar.disabled", &incoming)
        .unwrap();
    assert!(files.read("mods/old.jar.disabled").unwrap().is_none());
    files.backup("mods/new.jar.disabled", "release").unwrap();
    assert!(files.read("mods/new.jar.disabled").unwrap().is_none());
    assert_eq!(
        fs::read(
            ManagedFile::InstancePackBackup
                .path(&stage)
                .join("release/mods/new.jar.disabled")
        )
        .unwrap(),
        b"after"
    );
}

#[cfg(unix)]
#[test]
fn private_edits_refuse_links_in_parent_directories() {
    let root = tempfile::tempdir().unwrap();
    let stage = root.path().join("stage");
    fs::create_dir(&stage).unwrap();
    let outside = root.path().join("outside.jar");
    fs::write(&outside, b"keep").unwrap();
    std::os::unix::fs::symlink(root.path(), stage.join("mods")).unwrap();
    assert!(
        InstanceFiles::new(&stage)
            .remove("mods/outside.jar")
            .is_err()
    );
    assert_eq!(fs::read(outside).unwrap(), b"keep");
}

#[test]
fn walking_a_directory_lists_regular_files_in_order() {
    let root = tempfile::tempdir().unwrap();
    let instance = root.path().join("instance");
    fs::create_dir_all(instance.join("mods/nested")).unwrap();
    fs::create_dir_all(instance.join("config")).unwrap();
    fs::write(instance.join("mods/b.jar"), b"b").unwrap();
    fs::write(instance.join("mods/nested/a.jar"), b"a").unwrap();
    fs::write(instance.join("config/options.txt"), b"c").unwrap();
    let tree = DiagnosticDirectory::open(&instance)
        .unwrap()
        .walk()
        .unwrap();
    let paths: Vec<&str> = tree.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(
        paths,
        ["config/options.txt", "mods/b.jar", "mods/nested/a.jar"]
    );
    assert_eq!(tree.skipped, 0);
    let written = fs::metadata(instance.join("mods/b.jar")).unwrap();
    let walked = &tree.files[1];
    assert_eq!(walked.size, 1);
    assert_eq!(walked.modified, written.modified().ok());
}

#[cfg(unix)]
#[test]
fn walking_a_directory_skips_links_and_unnamed_entries() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let instance = root.path().join("instance");
    fs::create_dir_all(instance.join("mods")).unwrap();
    fs::write(instance.join("mods/a.jar"), b"a").unwrap();
    symlink(instance.join("mods/a.jar"), instance.join("mods/link.jar")).unwrap();
    fs::hard_link(instance.join("mods/a.jar"), instance.join("mods/hard.jar")).unwrap();
    let tree = DiagnosticDirectory::open(&instance)
        .unwrap()
        .walk()
        .unwrap();
    assert!(tree.files.is_empty());
    assert_eq!(tree.skipped, 3);
}
