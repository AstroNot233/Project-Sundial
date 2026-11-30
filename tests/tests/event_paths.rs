// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The view observes install and launch completion through typed events.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

const LAUNCHES: &str = include_str!("../../apps/frontend/src/launches.rs");
const INSTALLS: &str = include_str!("../../apps/frontend/src/installations.rs");
const ACTIONS: &str = include_str!("../../apps/frontend/src/panel/instances/actions.rs");
const SUBSCRIPTIONS: &str = include_str!("../../apps/frontend/src/event_subscriptions.rs");
const ACCOUNTS: &str = include_str!("../../apps/frontend/src/panel/accounts.rs");
const ACCOUNTS_STATE: &str = include_str!("../../apps/frontend/src/panel/accounts/view_state.rs");
const JAVA: &str = include_str!("../../apps/frontend/src/panel/java/mod.rs");
const INSTANCE_CHANGES: &str = include_str!("../../apps/frontend/src/panel/instances/changes.rs");
const WORKER_MANIFEST: &str = include_str!("../../apps/core/lib/Cargo.toml");
const WORKER_LIFECYCLE: &str = include_str!("../../apps/core/lib/src/client/lifecycle.rs");
const EVENT_MANIFEST: &str = include_str!("../../apps/event/Cargo.toml");
const EVENT_LIB: &str = include_str!("../../apps/event/src/lib.rs");
const FRONTEND_LIB: &str = include_str!("../../apps/frontend/src/lib.rs");
const PLATFORM_ENTRY: &str = include_str!("../../platforms/entry.rs");
const CRATE_GUIDE: &str = include_str!("../../.agents/docs/crates.md");
const EVENT_README: &str = include_str!("../../apps/event/README.md");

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
    assert!(!ACCOUNTS.contains("observe_sign_in_commit"));
    assert!(!ACCOUNTS.contains("AccountCommitted"));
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

#[test]
fn workers_cannot_publish_desktop_events() {
    let workers = repository_root().join("apps/core/lib");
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
        "apps/frontend/src",
        "apps/core/lib",
        "apps/plugins",
        "platforms",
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
                ],
                "composes or publishes the desktop bus",
            );
        });
    }
}

#[test]
fn desktop_startup_requires_the_event_bus() {
    assert!(FRONTEND_LIB.contains("DesktopLifecycle::start()?"));
    assert!(PLATFORM_ENTRY.contains("frontend::run(IMAGES)"));
    assert!(PLATFORM_ENTRY.contains("std::process::ExitCode::FAILURE"));
    for source in [FRONTEND_LIB, PLATFORM_ENTRY] {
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
fn event_crate_has_no_compile_time_registration_scaffold() {
    assert!(!EVENT_MANIFEST.contains("inventory"));
    assert!(!EVENT_LIB.contains("__private"));
    assert!(!EVENT_LIB.contains("ScopeFilter"));
    let root = repository_root();
    for path in [
        "apps/event/src/macros.rs",
        "tests/apps/event/tests/inventory.rs",
        "tests/apps/event/tests/inventory_conflict.rs",
        "tests/apps/event/tests/signatures.md",
    ] {
        assert!(
            !root.join(path).exists(),
            "{path} is dead compile-time event scaffolding"
        );
    }
}

#[test]
fn profile_install_path_has_no_progress_callback() {
    assert!(INSTALLS.contains("request.install(&task_directory)"));
    assert!(!INSTALLS.contains("request.install(&task_directory, |_| {})"));
    let installation = include_str!("../../apps/core/src/desktop/installation.rs");
    assert!(installation.contains("pub fn install(self, directory: &Path)"));
}

#[test]
fn terminal_reliability_and_progress_coalescing_are_documented() {
    for phrase in [
        "Progress observations are sampled at most once per 250 ms per attempt",
        "Repeating progress and snapshot notifications use a latest-value mailbox",
        "Ordered committed state keeps its bounded channel",
        "one terminal `Exited`, `Failed` or `Canceled` outcome",
        "dispatch diagnostics, reap worker processes, then release storage",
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

#[test]
fn event_payload_fields_are_credential_free() {
    let desktop = repository_root().join("apps/core/src/desktop");
    for_rust_file(&desktop, &|path, source| {
        assert_fields_credential_free(path, &payload_fields(source));
    });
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

fn assert_fields_credential_free(path: &Path, fields: &[String]) {
    const BANNED: [&str; 7] = [
        "token",
        "password",
        "secret",
        "credential",
        "api_key",
        "apikey",
        "session",
    ];
    for field in fields {
        let lower = field.to_ascii_lowercase();
        assert!(
            !BANNED.iter().any(|banned| lower.contains(banned)),
            "{path:?} event payload field {field} exposes a credential"
        );
    }
}

fn payload_fields(source: &str) -> Vec<String> {
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    let payloads: HashSet<String> = file
        .items
        .iter()
        .filter_map(|item| {
            let syn::Item::Impl(item) = item else {
                return None;
            };
            let (path, _) = item.trait_.as_ref()?;
            if !path.is_ident("EventPayload") {
                return None;
            }
            let syn::Type::Path(target) = &*item.self_ty else {
                return None;
            };
            Some(target.path.segments.last()?.ident.to_string())
        })
        .collect();
    let mut fields = Vec::new();
    for item in &file.items {
        collect_payload_fields(item, &payloads, &mut fields);
    }
    fields
}

fn collect_payload_fields(item: &syn::Item, payloads: &HashSet<String>, output: &mut Vec<String>) {
    match item {
        syn::Item::Struct(item) if payloads.contains(&item.ident.to_string()) => {
            collect_fields(&item.fields, output);
        }
        syn::Item::Enum(item) if payloads.contains(&item.ident.to_string()) => {
            for variant in &item.variants {
                collect_fields(&variant.fields, output);
            }
        }
        _ => {}
    }
}

fn collect_fields(fields: &syn::Fields, output: &mut Vec<String>) {
    if let syn::Fields::Named(named) = fields {
        output.extend(
            named
                .named
                .iter()
                .filter_map(|field| field.ident.as_ref().map(ToString::to_string)),
        );
    }
}

fn repository_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn for_rust_file(root: &Path, verify: &impl Fn(&Path, &str)) {
    for_entry(
        root,
        &|path: &Path| path.extension().is_some_and(|extension| extension == "rs"),
        verify,
    );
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
