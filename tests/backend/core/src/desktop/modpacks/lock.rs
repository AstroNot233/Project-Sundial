// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn locks_record_verified_downloads_and_hash_bundled_files() {
    let root = tempfile::tempdir().unwrap();
    let plan = super::super::acquisition::tests::fixture(root.path(), &[("example.jar", 3)]);
    let staging = tempfile::tempdir().unwrap();
    let destination = staging.path();
    std::fs::create_dir_all(destination.join("mods")).unwrap();
    std::fs::create_dir_all(destination.join("config")).unwrap();
    std::fs::write(destination.join("mods/example.jar"), b"abc").unwrap();
    std::fs::write(destination.join("config/bundled.txt"), b"abc").unwrap();
    let cancel = Cancellation::default();
    let lock = build_lock(&plan, destination, &cancel).unwrap();
    assert_eq!(lock.files.len(), 2);
    assert!(
        lock.files
            .values()
            .all(|file| file.sha1 == "a9993e364706816aba3e25717850c26c9cd0d89d" && file.size == 3)
    );
    assert!(preserved("saves/world/level.dat"));
    assert!(preserved("options.txt"));
    assert!(preserved("servers.dat"));
    assert!(!preserved("config/options.txt"));
    cancel.cancel();
    assert!(build_lock(&plan, destination, &cancel).is_err());
}
