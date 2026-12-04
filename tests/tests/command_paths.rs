// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The command path keeps backend scheduling inside Core and settings
//! finalization in its one owner module.

use std::fs;
use std::path::{Path, PathBuf};

const SETTINGS_FINALIZE: &str = include_str!("../../apps/core/src/desktop/settings/finalize.rs");
const SETTINGS_COMMAND: &str = include_str!("../../apps/core/src/desktop/settings/command.rs");
const SETTINGS_FACADE: &str = include_str!("../../apps/core/src/desktop/settings/facade.rs");
const ENVIRONMENT: &str = include_str!("../../apps/frontend/src/panel/environment/mod.rs");
const LANGUAGE: &str = include_str!("../../apps/frontend/src/panel/environment/language.rs");
const SOURCES: &str = include_str!("../../apps/frontend/src/panel/service_sources.rs");
const GLOBAL_HEAP: &str = include_str!("../../apps/frontend/src/panel/java/memory.rs");
const INSTANCE_SETTINGS: &str = include_str!("../../apps/core/src/desktop/instance_settings.rs");
const SETTINGS_COMMANDS: &str =
    include_str!("../../apps/frontend/src/panel/environment/settings_commands.rs");
const SETTINGS_COMMANDS_STATE: &str =
    include_str!("../../apps/frontend/src/panel/environment/settings_commands/state.rs");
const SCHEDULER_LIB: &str = include_str!("../../shared/scheduler/src/lib.rs");

#[test]
fn scheduler_packages_hold_no_global_state_or_owner_types() {
    let root = repository_root();
    for directory in ["shared/scheduler/src", "shared/scheduler-backend/src"] {
        for_each_rust_file(&root.join(directory), &mut assert_pure_scheduler_source);
    }
    assert!(!SCHEDULER_LIB.contains("BackendScheduler"));
    assert!(!SCHEDULER_LIB.contains("Pipeline"));
}

fn assert_pure_scheduler_source(path: &Path, source: &str) {
    for banned in [
        "static mut ",
        "thread_local!",
        "DesktopEvents",
        "gpui",
        "axlauncher_core",
        "axlauncher_frontend",
    ] {
        assert!(!source.contains(banned), "{path:?} names {banned}");
    }
}

#[test]
fn settings_finalization_owns_the_commit_and_publication() {
    let reserve_section = SETTINGS_FINALIZE
        .split_once("fn reserve(")
        .expect("settings reserve")
        .1;
    let _reserve = reserve_section
        .find("try_reserve_pair(")
        .expect("settings reserves a pair");
    let commit_section = SETTINGS_FINALIZE
        .split_once("fn commit(")
        .expect("settings commit")
        .1;
    assert!(commit_section.contains("spawn_blocking(move || commit_settings("));
    let (_, write) = SETTINGS_FINALIZE
        .split_once("fn commit_settings(")
        .expect("settings write");
    assert!(write.contains("state::try_update_settings"));
    let publish_section = SETTINGS_FINALIZE
        .split_once("fn publish(")
        .expect("settings publish")
        .1;
    assert!(publish_section.contains("SettingsRequestSettled"));
    assert!(
        SETTINGS_FINALIZE.find("fn reserve(").unwrap_or_default()
            < SETTINGS_FINALIZE.find("fn commit(").unwrap_or_default()
    );
    assert!(
        SETTINGS_FINALIZE.find("fn commit(").unwrap_or_default()
            < SETTINGS_FINALIZE.find("fn publish(").unwrap_or_default()
    );
    assert!(SETTINGS_FINALIZE.contains("tokio::task::spawn_blocking"));
    assert!(SETTINGS_FINALIZE.contains("fn observe("));
    assert!(!SETTINGS_COMMAND.contains("publish_reserved"));
    assert!(!SETTINGS_COMMAND.contains("update_settings"));
    assert!(!SETTINGS_COMMAND.contains("DesktopEvents"));
    assert!(!SETTINGS_COMMAND.contains("Reservation"));
    assert!(!SETTINGS_FACADE.contains("publish_reserved"));
    assert!(SETTINGS_FACADE.contains("SettingsClient"));
}

#[test]
fn settings_frontend_submits_and_never_blocks() {
    for source in [
        ENVIRONMENT,
        LANGUAGE,
        SOURCES,
        SETTINGS_COMMANDS,
        SETTINGS_COMMANDS_STATE,
        GLOBAL_HEAP,
    ] {
        for banned in [
            "update_settings",
            "load_settings",
            "block_on(",
            "std::sync::Mutex",
            "DesktopSettings::new",
        ] {
            assert!(
                !source.contains(banned),
                "settings frontend contains {banned}"
            );
        }
    }
    assert!(ENVIRONMENT.contains("submit_settings("));
    assert!(LANGUAGE.contains("submit_settings("));
    assert!(SOURCES.contains("submit_settings("));
    assert!(GLOBAL_HEAP.contains("submit_global_heap("));
    assert!(!INSTANCE_SETTINGS.contains("set_global_heap("));
    assert!(!INSTANCE_SETTINGS.contains("state::try_update_settings"));
    assert!(ENVIRONMENT.contains("SettingsRequest"));
}

#[test]
fn desktop_payloads_use_the_state_version_envelope() {
    let desktop = repository_root().join("apps/core/src/desktop");
    for_each_rust_file(&desktop, &mut |path, source| {
        for payload in source.split("impl EventPayload for ").skip(1) {
            let schema = payload
                .lines()
                .find(|line| line.contains("const SCHEMA_VERSION"))
                .expect("desktop payload declares its envelope schema");
            assert!(
                schema.ends_with("= crate::desktop::EVENT_SCHEMA_VERSION;"),
                "{path:?} does not use the desktop envelope schema"
            );
        }
        if source.contains(".with_state_version(") {
            let relative = path.strip_prefix(&desktop).unwrap();
            assert!(
                [Path::new("instances.rs"), Path::new("settings/finalize.rs")].contains(&relative),
                "{path:?} assigns a version outside the committed state publishers"
            );
        }
    });
}

#[test]
fn the_frontend_cannot_name_the_backend_scheduler() {
    let frontend = repository_root().join("apps/frontend/src");
    for_each_rust_file(&frontend, &mut |path, source| {
        assert!(
            !source.contains("axlauncher_scheduler_backend"),
            "{path:?} names the backend scheduler package"
        );
        assert!(
            !source.contains("BackendScheduler") && !source.contains("Pipeline"),
            "{path:?} names a backend scheduler type"
        );
        assert!(
            !source.contains("DesktopSettings"),
            "{path:?} names the internal settings wiring"
        );
    });
}

#[test]
fn modpack_queries_and_installs_enter_through_the_facade() {
    let root = repository_root();
    let frontend = root.join("apps/frontend/src");
    for_each_rust_file(&frontend, &mut |path, source| {
        for banned in [
            "DesktopModpacks",
            "ModpackInstallHandle",
            "ModpackClient::new",
            "StagedInstance",
        ] {
            assert!(!source.contains(banned), "{path:?} names {banned}");
        }
    });
    for_each_rust_file(&frontend.join("modpacks"), &mut |path, source| {
        for banned in [
            "block_on(",
            "background_spawn(",
            "EventBus",
            "spawn_blocking(",
        ] {
            assert!(!source.contains(banned), "{path:?} uses {banned}");
        }
    });
    let facade = include_str!("../../apps/core/src/desktop/modpacks/facade.rs");
    assert!(facade.contains(".query(") && facade.contains(".submit_cancellable("));
    let java = include_str!("../../apps/frontend/src/panel/java/install_events.rs");
    assert!(java.contains("ModpackInstallTerminal") && java.contains("self.refresh(cx)"));
    for owner in ["command.rs", "install.rs", "acquisition.rs"] {
        let source =
            fs::read_to_string(root.join("apps/core/src/desktop/modpacks").join(owner)).unwrap();
        assert!(!source.contains("DesktopEvents") && !source.contains("publish_reserved"));
    }
}

#[test]
fn content_mutations_enter_through_the_injected_facade() {
    let root = repository_root();
    for_each_rust_file(&root.join("apps/frontend/src"), &mut |path, source| {
        for bypass in [
            "DesktopContent::new",
            "ContentClient::new",
            "ContentOperationTerminal",
        ] {
            assert!(!source.contains(bypass), "{path:?} uses {bypass}");
        }
    });
    let client = include_str!("../../apps/core/src/desktop/events/content/operations/client.rs");
    assert!(client.contains(".command_pipeline("));
    let facade = include_str!("../../apps/core/src/desktop/events/content/operations/submit.rs");
    assert!(facade.contains(".try_submit_cancellable("));
    let handler = include_str!("../../apps/core/src/desktop/events/content/operations/command.rs");
    for bypass in ["DesktopEvents", "publish_reserved", "hold_mutation"] {
        assert!(!handler.contains(bypass));
    }
}

#[test]
fn desktop_writes_enter_through_the_observing_core_services() {
    let frontend = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/frontend/src");
    verify_desktop_event_paths(&frontend, &frontend);
}

fn verify_desktop_event_paths(root: &Path, directory: &Path) {
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            verify_desktop_event_paths(root, &path);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            verify_desktop_source(root, &path);
        }
    }
}

fn verify_desktop_source(root: &Path, path: &Path) {
    const DIRECT_PATHS: [&str; 28] = [
        "profile::create",
        "StagedProfile",
        "delete_folder",
        "set_memory_if_current",
        "rename_if_current",
        "rename_with_folder_if_current",
        "state::javas",
        "Document::Profile",
        "AccountSelectionChanged",
        "ImportEvent::Installed",
        "apply_heap_snapshot",
        "DesktopEvents::default",
        "DesktopLifecycle::default",
        "Option<DesktopEvents>",
        "Option<DesktopLifecycle>",
        "NoBus",
        "no_bus",
        "without_events",
        "fallback_events",
        "EventBus",
        "try_publish",
        "close_with",
        "publish_reserved",
        "subscribe_lossy",
        "AccountCommitted",
        "update_settings",
        "load_settings",
        "SettingsData",
    ];
    let source = fs::read_to_string(path).unwrap();
    for bypass in DIRECT_PATHS {
        assert!(
            !source.contains(bypass),
            "{path:?} bypasses Core via {bypass}"
        );
    }
    if source.contains("refresh_for(") {
        let relative = path.strip_prefix(root).unwrap();
        assert!(
            ["panel/instances.rs", "panel/instances/changes.rs",]
                .iter()
                .any(|allowed| relative == Path::new(allowed)),
            "{path:?} initiates profile discovery outside the committed event handlers"
        );
    }
}

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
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
