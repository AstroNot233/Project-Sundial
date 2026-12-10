// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The view observes install and launch completion through typed events.

use std::fs;
use std::path::Path;

#[path = "event_paths/credentials.rs"]
mod credentials;

#[path = "event_paths/frontend_boundary.rs"]
mod frontend_boundary;

#[path = "event_paths/settings.rs"]
mod settings;

const LAUNCHES: &str = include_str!("../../frontend/app/src/launches.rs");
const INSTALLS: &str = include_str!("../../frontend/app/src/panel/profile_creation/destination.rs");
const ACTIONS: &str = include_str!("../../frontend/app/src/panel/instances/actions.rs");
const LAUNCH_SESSION: &str =
    include_str!("../../frontend/app/src/panel/instances/launch_session.rs");
const SUBSCRIPTIONS: &str = include_str!("../../frontend/app/src/event_subscriptions.rs");
const ACCOUNTS: &str = include_str!("../../frontend/app/src/panel/accounts.rs");
const ACCOUNTS_STATE: &str = include_str!("../../frontend/app/src/panel/accounts/view_state.rs");
const JAVA: &str = include_str!("../../frontend/app/src/panel/java.rs");
const INSTANCE_CHANGES: &str = include_str!("../../frontend/app/src/panel/instances/changes.rs");
const WORKER_MANIFEST: &str = include_str!("../../backend/workers/host/Cargo.toml");
const WORKER_LIFECYCLE: &str = include_str!("../../backend/workers/host/src/client/lifecycle.rs");
const EVENT_MANIFEST: &str = include_str!("../../backend/event/Cargo.toml");
const EVENT_LIB: &str = include_str!("../../backend/event/src/lib.rs");
const FRONTEND_LIB: &str = include_str!("../../frontend/app/src/lib.rs");
const CRATE_GUIDE: &str = include_str!("../../.agents/docs/crates.md");
const EVENT_README: &str = include_str!("../../backend/event/README.md");
const CONTENT_TASKS: &str = include_str!("../../backend/core/src/desktop/events/content/tasks.rs");
const CONTENT_OBSERVE: &str =
    include_str!("../../backend/core/src/desktop/events/content/observe.rs");
const CONTENT_FINALIZE: &str =
    include_str!("../../backend/core/src/desktop/events/content/operations/finalize.rs");
const DESKTOP_LIFECYCLE: &str = include_str!("../../backend/core/src/desktop/events/lifecycle.rs");
const CONTENT_DEBUG: &str = include_str!("../../frontend/app/src/panel/instances/content_index.rs");
const CONTENT_RELOAD: &str =
    include_str!("../../frontend/app/src/panel/instances/content_index/reload.rs");
const CONTENT_ACTIONS: &str =
    include_str!("../../frontend/app/src/panel/instances/content_index/actions.rs");
const HOST_ENTRY: &str = include_str!("../../host/entry/src/lib.rs");
const HOST_BOOTSTRAP: &str = include_str!("../../backend/core/src/host_bootstrap.rs");

#[test]
fn content_refreshes_keep_progress_and_reserved_terminals_out_of_the_root_lane() {
    assert!(CONTENT_TASKS.contains("EventScope::Instance"));
    assert!(CONTENT_TASKS.contains("reserve(EventScope::System, Duration::ZERO)"));
    assert!(!CONTENT_TASKS.contains("EventScope::Root"));
    assert!(CONTENT_OBSERVE.contains("LifecyclePhase::Progress"));
    assert!(CONTENT_OBSERVE.contains("publish_reserved("));
    assert!(DESKTOP_LIFECYCLE.contains("close_content();"));
    assert!(CONTENT_DEBUG.contains("subscribe_latest("));
    assert!(CONTENT_RELOAD.contains("subscribe_event::<ContentRefreshTerminal>"));
    assert!(!CONTENT_ACTIONS.contains("ContentOperationTerminal"));
    assert!(CONTENT_ACTIONS.contains("operation.result().await"));
}

#[test]
fn content_operations_reserve_terminal_delivery_in_the_system_lane() {
    assert!(CONTENT_FINALIZE.contains("try_reserve(EventScope::System)"));
    assert!(CONTENT_FINALIZE.contains("publish_reserved("));
    assert!(!CONTENT_FINALIZE.contains("EventScope::Root"));
}

#[test]
fn launch_state_comes_from_the_event_stream() {
    assert!(LAUNCHES.contains("LaunchEvent"));
    assert!(LAUNCHES.contains("LaunchTerminal"));
    assert!(!LAUNCHES.contains("watch::channel"));
    assert!(
        include_str!("../../frontend/app/src/panel/instances/launch_session.rs")
            .contains("apply_launch_terminal")
    );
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
    assert!(!ACCOUNTS.contains("observe_sign_in_commit"));
    assert!(!ACCOUNTS.contains("AccountCommitted"));
    assert!(ACCOUNTS_STATE.contains("account_events.subscribe("));
    assert!(!ACCOUNTS_STATE.contains("account_events.subscribe_latest("));
    let install_events = include_str!("../../frontend/app/src/panel/java/install_events.rs");
    assert!(JAVA.contains("watch_installs") && install_events.contains("subscribe_latest"));
    assert!(!JAVA.contains("install_events:"));
    assert!(INSTANCE_CHANGES.contains("PanelSubscriptions"));
    assert!(INSTANCE_CHANGES.contains("subscribe_mapped"));
}

#[test]
fn progress_uses_bounded_latest_value_delivery() {
    assert!(INSTALLS.contains("subscribe_latest"));
    assert!(LAUNCHES.contains("subscribe_latest"));
    assert!(!INSTALLS.contains("subscribe_lossy"));
    assert!(!LAUNCHES.contains("subscribe_lossy"));
    assert!(LAUNCH_SESSION.contains("updates.latest()"));
    assert!(LAUNCH_SESSION.contains("updates.try_latest()"));
}

#[test]
fn worker_lifecycle_has_no_desktop_event_dependency() {
    assert!(!WORKER_MANIFEST.contains("axlauncher_event"));
    assert!(!WORKER_LIFECYCLE.contains("mpsc"));
    assert!(!WORKER_LIFECYCLE.contains("EventEnvelope"));
}

#[test]
fn workers_cannot_publish_desktop_events() {
    let workers = repository_root().join("backend/workers");
    for_rust_file(&workers, &|path, source| {
        assert_absent(
            path,
            source,
            &[
                "axlauncher_event",
                "EventPayload",
                "EventEnvelope",
                "DesktopEvents",
                "try_publish",
                "close_with",
                "ReserveError",
                "ScopedRegistration",
            ],
            "links worker code to the desktop event bus",
        );
    });
    for_manifest(&workers, &|path, source| {
        assert!(
            !source.contains("axlauncher_event"),
            "{path:?} depends on the desktop event crate"
        );
    });
}

#[test]
fn only_core_composes_and_publishes_the_desktop_bus() {
    let root = repository_root();
    for directory in [
        "frontend/app/src",
        "backend/workers",
        "backend/owners/modpack",
        "host",
        "tools",
    ] {
        for_rust_file(&root.join(directory), &|path, source| {
            assert_absent(
                path,
                source,
                &[
                    "EventBus",
                    "try_publish",
                    "close_with",
                    "publish_reserved",
                    "DesktopEvents::with_bus",
                    "EventBus::with_diagnostics",
                    "DesktopLifecycle::start",
                ],
                "composes or publishes the desktop bus",
            );
        });
    }
}

#[test]
fn desktop_startup_requires_the_event_bus() {
    assert!(HOST_BOOTSTRAP.contains("DesktopLifecycle::start()?"));
    assert!(HOST_ENTRY.contains("bootstrap::start(paths)?"));
    assert!(HOST_ENTRY.contains("axlauncher_frontend::run("));
    assert!(HOST_ENTRY.contains("std::process::ExitCode::FAILURE"));
    for source in [HOST_BOOTSTRAP, HOST_ENTRY] {
        assert_text_absent(
            source,
            &[
                "DesktopEvents::default",
                "DesktopLifecycle::default",
                "Option<DesktopEvents>",
                "Option<DesktopLifecycle>",
                "NoBus",
                "no_bus",
                "without_events",
                "fallback_events",
            ],
            "desktop startup has a no-bus fallback",
        );
    }
}

#[test]
fn frontend_receives_bootstrap_instead_of_owning_it() {
    assert!(!FRONTEND_LIB.contains("init_from_environment"));
    assert!(!FRONTEND_LIB.contains("images.dispatch"));
    assert!(HOST_ENTRY.contains("images.dispatch()"));
    assert!(HOST_ENTRY.contains("axlauncher_worker::Images as WorkerImages"));
    assert!(HOST_ENTRY.contains("bootstrap::initialize_logging"));
}

#[test]
fn event_crate_has_no_compile_time_registration_scaffold() {
    assert!(!EVENT_MANIFEST.contains("inventory"));
    assert!(!EVENT_LIB.contains("__private"));
    assert!(!EVENT_LIB.contains("ScopeFilter"));
    let root = repository_root();
    for path in [
        "backend/event/src/macros.rs",
        "tests/backend/event/tests/inventory.rs",
        "tests/backend/event/tests/inventory_conflict.rs",
        "tests/backend/event/tests/signatures.md",
    ] {
        assert!(
            !root.join(path).exists(),
            "{path} is dead compile-time event scaffolding"
        );
    }
}

#[test]
fn profile_install_path_has_no_progress_callback() {
    let launch_installation =
        include_str!("../../backend/core/src/desktop/launching/installation.rs");
    assert!(launch_installation.contains("request.install_profile(instance)"));
    let installation = include_str!("../../backend/core/src/desktop/installation/service.rs");
    assert!(installation.contains("pub fn install(self, directory: &Path)"));
}

#[test]
fn terminal_reliability_and_progress_coalescing_are_documented() {
    for phrase in [
        "Progress observations are sampled at most once per 250 ms per attempt",
        "Repeating progress and snapshot notifications use a latest-value mailbox",
        "Ordered committed state keeps its bounded channel",
        "is exactly one of `Exited`, `Stopped`, `StartupFailed`, `Crashed`, `Failed` or",
        "dispatch diagnostics, reap worker processes, flush and join the file sink, then release storage",
        "Workers never publish desktop events",
    ] {
        assert!(
            CRATE_GUIDE.contains(phrase),
            "document event boundary: {phrase}"
        );
    }
    for phrase in [
        "Use the event ID as the idempotency key for those effects",
        "An event ID is reserved until dispatch finishes",
        "Use credential-free payloads",
    ] {
        assert!(
            EVENT_README.contains(phrase),
            "document event contract: {phrase}"
        );
    }
}

fn assert_absent(path: &Path, source: &str, banned: &[&str], context: &str) {
    for token in banned {
        assert!(!source.contains(token), "{path:?} {context} via {token}");
    }
}

fn assert_text_absent(source: &str, banned: &[&str], context: &str) {
    for token in banned {
        assert!(!source.contains(token), "{context} via {token}");
    }
}

fn repository_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn for_rust_file(root: &Path, verify: &impl Fn(&Path, &str)) {
    for_each_rust_file(root, &mut |path, source| verify(path, source));
}

fn for_each_rust_file(root: &Path, visit: &mut impl FnMut(&Path, &str)) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.map(Result::unwrap) {
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            for_each_rust_file(&path, visit);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            visit(&path, &fs::read_to_string(&path).unwrap());
        }
    }
}

fn for_manifest(root: &Path, verify: &impl Fn(&Path, &str)) {
    for_entry(
        root,
        &|path: &Path| path.file_name().is_some_and(|name| name == "Cargo.toml"),
        verify,
    );
}

fn for_entry(root: &Path, include: &impl Fn(&Path) -> bool, verify: &impl Fn(&Path, &str)) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.map(Result::unwrap) {
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            for_entry(&path, include, verify);
        } else if kind.is_file() && include(&path) {
            verify(&path, &fs::read_to_string(&path).unwrap());
        }
    }
}
