// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn upgrade_edits_only_the_private_copy_and_preserves_player_files() {
    let root = tempfile::tempdir().unwrap();
    let stage = StagedProfile::new(&root.path().join("profiles")).unwrap();
    let incoming = root.path().join("verified.jar");
    let previous = PackPath::parse("mods/old.jar.disabled").unwrap();
    let next = PackPath::parse("mods/new.jar.disabled").unwrap();
    let options = PackPath::parse("options.txt").unwrap();
    fs::write(&incoming, b"before").unwrap();
    stage.write_upgrade_file(&previous, &incoming).unwrap();
    fs::write(&incoming, b"after").unwrap();
    stage
        .replace_upgrade_file(&previous, &next, &incoming)
        .unwrap();
    assert!(stage.upgrade_pack_file(&previous).unwrap().is_none());
    assert_eq!(
        fs::read(stage.upgrade_pack_file(&next).unwrap().unwrap()).unwrap(),
        b"after"
    );
    fs::write(&incoming, b"player settings").unwrap();
    stage.write_upgrade_file(&options, &incoming).unwrap();
    assert!(stage.delete_upgrade_file(&options).is_err());
    assert!(stage.backup_upgrade_file(&options, "release").is_err());
    assert_eq!(
        fs::read(stage.upgrade_pack_file(&options).unwrap().unwrap()).unwrap(),
        b"player settings"
    );
    stage.backup_upgrade_file(&next, "release").unwrap();
    assert!(stage.upgrade_pack_file(&next).unwrap().is_none());
    assert_eq!(
        fs::read(
            ManagedFile::InstancePackBackup
                .path(stage.directory())
                .join("release/mods/new.jar.disabled")
        )
        .unwrap(),
        b"after"
    );
}

#[cfg(unix)]
#[test]
fn pack_upgrade_refuses_links_in_parent_directories() {
    let root = tempfile::tempdir().unwrap();
    let stage = StagedProfile::new(&root.path().join("profiles")).unwrap();
    let path = PackPath::parse("mods/outside.jar").unwrap();
    let outside = root.path().join("outside.jar");
    fs::write(&outside, b"keep").unwrap();
    std::os::unix::fs::symlink(root.path(), stage.directory().join("mods")).unwrap();
    assert!(stage.delete_upgrade_file(&path).is_err());
    assert_eq!(fs::read(outside).unwrap(), b"keep");
}
