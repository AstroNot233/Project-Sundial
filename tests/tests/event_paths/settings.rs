// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

const SETTINGS_FINALIZER: &str =
    include_str!("../../../backend/core/src/desktop/settings/finalize.rs");
const ROOTS: &str = include_str!("../../../frontend/app/src/panel/environment/minecraft_roots.rs");

#[test]
fn root_preferences_share_the_settings_pipeline_and_locked_update() {
    assert!(SETTINGS_FINALIZER.contains("try_reserve_pair"));
    assert!(SETTINGS_FINALIZER.contains("state::try_update_settings"));
    assert!(SETTINGS_FINALIZER.contains("roots.apply(paths, data)"));
    assert!(ROOTS.contains("submit_settings("));
    assert!(!ROOTS.contains("update_settings"));
    assert!(!ROOTS.contains("load_settings"));
}
