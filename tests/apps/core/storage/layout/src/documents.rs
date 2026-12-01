// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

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
