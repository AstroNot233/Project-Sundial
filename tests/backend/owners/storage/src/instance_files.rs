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
