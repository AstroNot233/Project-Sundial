// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn a_preview_only_plans_mods_in_a_mixed_content_instance() {
    let root = tempfile::tempdir().unwrap();
    let data = axlauncher_storage::DataDir::isolated(root.path()).unwrap();
    let instance = super::super::tests::fixture(&data);
    let packs = instance.directory().join("resourcepacks");
    std::fs::create_dir(&packs).unwrap();
    std::fs::write(packs.join("textures.zip"), b"pack").unwrap();
    let lifecycle = crate::desktop::events::DesktopLifecycle::start().unwrap();
    let content = crate::desktop::bootstrap::content_client(&lifecycle.events()).bind(data);
    let _hold = content.hold_upgrade_source(&instance).unwrap();

    let (mods, _) =
        crate::desktop::on_test_runtime(content.plan_upgrade_mods(&instance, &Game::new("1.21.1")))
            .unwrap()
            .unwrap();
    assert_eq!(mods.len(), 1);
    assert_eq!(mods[0].path(), "mods/example.jar");
}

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
        axlauncher_domain::ResourceKind::Mod,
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
        |name| profile::ContentDestination::Mods.accepts(name),
    )
    .unwrap();
    verify_upgrade_mods(&staged, &planned).unwrap();

    std::fs::write(jar, b"change").unwrap();
    assert!(verify_upgrade_mods(&staged, &planned).is_err());
}
