// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The view observes install and launch completion through typed events.

const LAUNCHES: &str = include_str!("../../apps/frontend/src/launches.rs");
const INSTALLS: &str = include_str!("../../apps/frontend/src/installations.rs");
const ACTIONS: &str = include_str!("../../apps/frontend/src/panel/instances/actions.rs");
const SUBSCRIPTIONS: &str = include_str!("../../apps/frontend/src/event_subscriptions.rs");
const ACCOUNTS: &str = include_str!("../../apps/frontend/src/panel/accounts.rs");
const ACCOUNTS_SUBSCRIPTIONS: &str =
    include_str!("../../apps/frontend/src/panel/accounts/subscriptions.rs");
const ACCOUNTS_STATE: &str = include_str!("../../apps/frontend/src/panel/accounts/view_state.rs");
const JAVA: &str = include_str!("../../apps/frontend/src/panel/java/mod.rs");
const INSTANCE_CHANGES: &str = include_str!("../../apps/frontend/src/panel/instances/changes.rs");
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
fn panels_own_their_subscription_lifecycle() {
    assert!(SUBSCRIPTIONS.contains("PanelSubscriptions"));
    assert!(SUBSCRIPTIONS.contains("LatestReceiver"));
    assert!(SUBSCRIPTIONS.contains("pub(crate) fn rebind"));
    assert!(!SUBSCRIPTIONS.contains("subscribe_lossy"));
    assert!(!SUBSCRIPTIONS.contains("Overflow::Lossy"));
    assert!(ACCOUNTS_SUBSCRIPTIONS.contains("AccountCommitted"));
    assert!(!ACCOUNTS.contains("observe_sign_in_commit"));
    assert!(ACCOUNTS_STATE.contains("account_events.subscribe("));
    assert!(!ACCOUNTS_STATE.contains("account_events.subscribe_latest("));
    assert!(JAVA.contains("subscribe_latest"));
    assert!(!JAVA.contains("install_events"));
    assert!(INSTANCE_CHANGES.contains("PanelSubscriptions"));
    assert!(INSTANCE_CHANGES.contains("subscribe_mapped"));
}

#[test]
fn progress_uses_bounded_latest_value_delivery() {
    assert!(INSTALLS.contains("subscribe_latest"));
    assert!(LAUNCHES.contains("subscribe_latest"));
    assert!(!INSTALLS.contains("subscribe_lossy"));
    assert!(!LAUNCHES.contains("subscribe_lossy"));
    assert!(ACTIONS.contains("updates.latest()"));
    assert!(ACTIONS.contains("updates.try_latest()"));
}

#[test]
fn worker_lifecycle_has_no_desktop_event_dependency() {
    assert!(!WORKER_MANIFEST.contains("axlauncher_event"));
    assert!(!WORKER_LIFECYCLE.contains("mpsc"));
    assert!(!WORKER_LIFECYCLE.contains("EventEnvelope"));
}
