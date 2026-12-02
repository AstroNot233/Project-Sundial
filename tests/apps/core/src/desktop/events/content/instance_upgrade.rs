// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn a_staged_mod_changed_after_preview_invalidates_the_plan() {
    let root = tempfile::tempdir().unwrap();
    let staged = StagedProfile::new(root.path()).unwrap();
    let mods = staged.directory().join("mods");
    std::fs::create_dir(&mods).unwrap();
    let jar = mods.join("example.jar");
    std::fs::write(&jar, b"before").unwrap();
    let hash = hash_file(&jar, || false).unwrap();
    let data = axlauncher_storage::DataDir::isolated(root.path()).unwrap();
    let entries = vec![axlauncher_instance_content::ContentEntry::local(
        "mods/example.jar",
        hash.size,
        Some(hash.sha1),
        true,
        axlauncher_instance_content::UpdateState::NotApplicable,
    )];
    let planned = plan_upgrade_mods(
        &ContentIndex::new(&data),
        entries,
        None,
        true,
        false,
        profile::is_enabled_mod_filename,
    )
    .unwrap();
    verify_upgrade_mods(&staged, &planned).unwrap();

    std::fs::write(jar, b"change").unwrap();
    assert!(verify_upgrade_mods(&staged, &planned).is_err());
}
