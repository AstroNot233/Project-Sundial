// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The view observes install and launch completion through typed events.

const LAUNCHES: &str = include_str!("../../apps/frontend/src/launches.rs");
const INSTALLS: &str = include_str!("../../apps/frontend/src/installations.rs");
const ACTIONS: &str = include_str!("../../apps/frontend/src/panel/instances/actions.rs");
const WORKER_MANIFEST: &str = include_str!("../../apps/core/lib/Cargo.toml");
const WORKER_LIFECYCLE: &str = include_str!("../../apps/core/lib/src/client/lifecycle.rs");

#[test]
fn launch_state_comes_from_the_event_stream() {
    assert!(LAUNCHES.contains("LaunchEvent"));
    assert!(LAUNCHES.contains("LaunchTerminal"));
    assert!(!LAUNCHES.contains("watch::channel"));
    assert!(ACTIONS.contains("apply_launch_terminal"));
    assert!(!ACTIONS.contains("finish_launch"));
    assert!(!ACTIONS.contains("refresh_java_after_install"));
}

#[test]
fn install_state_comes_from_the_event_stream() {
    assert!(INSTALLS.contains("InstallEvent"));
    assert!(INSTALLS.contains("InstallTerminal"));
    assert!(!INSTALLS.contains("watch::channel"));
    assert!(!INSTALLS.contains("report_progress"));
}

#[test]
fn worker_lifecycle_has_no_desktop_event_dependency() {
    assert!(!WORKER_MANIFEST.contains("axlauncher_event"));
    assert!(!WORKER_LIFECYCLE.contains("mpsc"));
    assert!(!WORKER_LIFECYCLE.contains("EventEnvelope"));
}
