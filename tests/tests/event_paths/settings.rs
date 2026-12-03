// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

const DESKTOP_SETTINGS: &str = include_str!("../../../apps/core/src/desktop/settings/service.rs");
const ENVIRONMENT_SETTINGS: &str =
    include_str!("../../../apps/frontend/src/panel/environment/mod.rs");
const SERVICE_SOURCES: &str = include_str!("../../../apps/frontend/src/panel/service_sources.rs");

#[test]
fn settings_commits_reserve_before_the_write_and_publish_after() {
    let (_, commit) = DESKTOP_SETTINGS
        .split_once("fn commit_validated(")
        .expect("settings commit");
    let reserve = commit.find("self.reserve()").expect("event reservation");
    let write = commit
        .find("state::try_update_settings")
        .expect("owner write");
    let publish = commit.find("publish_reserved(").expect("publication");
    assert!(reserve < write);
    assert!(write < publish);
    for source in [ENVIRONMENT_SETTINGS, SERVICE_SOURCES] {
        assert!(!source.contains("update_settings"));
        assert!(!source.contains("load_settings"));
        assert!(source.contains("settings_service"));
    }
}
