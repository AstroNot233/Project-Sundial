// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

const SETTINGS_FINALIZER: &str =
    include_str!("../../../backend/core/src/desktop/settings/finalize.rs");
const ROOTS: &str = include_str!("../../../frontend/app/src/panel/environment/minecraft_roots.rs");
const WORKSPACE: &str = include_str!("../../../frontend/app/src/panel/environment/workspace.rs");

#[test]
fn root_preferences_use_a_locations_transaction_in_the_settings_pipeline() {
    assert!(SETTINGS_FINALIZER.contains("try_reserve_pair"));
    assert!(SETTINGS_FINALIZER.contains("state::try_update_settings"));
    assert!(SETTINGS_FINALIZER.contains("update_locations(&paths, |locations|"));
    assert!(SETTINGS_FINALIZER.contains("roots.apply(paths.clone(), locations)"));
    for source in [ROOTS, WORKSPACE] {
        assert!(source.contains("submit_settings("));
        assert!(!source.contains("update_settings"));
        assert!(!source.contains("load_settings"));
    }
}
