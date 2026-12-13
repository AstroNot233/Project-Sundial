// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::DataDir;

#[test]
fn scoped_documents_lock_beside_their_files() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    for (document, file_name, lock_name) in [
        (Document::Accounts, "accounts.json", "accounts.lock"),
        (Document::JavaCatalog, "javas.json", "javas.lock"),
        (Document::SeedMap, "seed-map.json", "seed-map.lock"),
    ] {
        let _guard = data.lock_document(document).unwrap();
        assert_eq!(
            data.document(document),
            root.path().join("settings").join(file_name)
        );
        assert!(root.path().join("settings").join(lock_name).is_file());
    }
}

#[test]
fn replacement_uses_an_instance_staging_folder_and_a_backup_beside_the_mod() {
    let instance = Path::new("example");
    let mods = instance.join("mods");
    assert_eq!(
        ManagedFile::InstanceContentStaging.path(instance),
        instance.join(".axl-staging")
    );
    assert_eq!(
        ManagedFile::ReplacedContent {
            file_name: "old.jar.disabled"
        }
        .path(&mods),
        mods.join("old.jar.disabled.axl-old")
    );
}
