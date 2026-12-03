// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The view observes install and launch completion through typed events.

use std::collections::{HashMap, HashSet};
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
const CRATE_GUIDE: &str = include_str!("../../.agents/docs/crates.md");
const EVENT_README: &str = include_str!("../../apps/event/README.md");
const CONTENT_TASKS: &str = include_str!("../../apps/core/src/desktop/events/content/tasks.rs");
const CONTENT_OBSERVE: &str = include_str!("../../apps/core/src/desktop/events/content/observe.rs");
const CONTENT_OPERATIONS: &str =
    include_str!("../../apps/core/src/desktop/events/content/operations.rs");
const DESKTOP_LIFECYCLE: &str = include_str!("../../apps/core/src/desktop/events/lifecycle.rs");
const CONTENT_DEBUG: &str =
    include_str!("../../apps/frontend/src/panel/instances/content_index.rs");
const CONTENT_ACTIONS: &str =
    include_str!("../../apps/frontend/src/panel/instances/content_index/actions.rs");
const HOST_ENTRY: &str = include_str!("../../host/entry/src/lib.rs");
const CORE_BOOTSTRAP: &str = include_str!("../../apps/core/src/desktop/events/bootstrap.rs");
const DESKTOP_SETTINGS: &str = include_str!("../../apps/core/src/desktop/settings.rs");
const ENVIRONMENT_SETTINGS: &str = include_str!("../../apps/frontend/src/panel/environment/mod.rs");
const SERVICE_SOURCES: &str = include_str!("../../apps/frontend/src/panel/service_sources.rs");

#[test]
fn content_refreshes_keep_progress_and_reserved_terminals_out_of_the_root_lane() {
    assert!(CONTENT_TASKS.contains("EventScope::Instance"));
    assert!(CONTENT_TASKS.contains("reserve(EventScope::System, Duration::ZERO)"));
    assert!(!CONTENT_TASKS.contains("EventScope::Root"));
    assert!(CONTENT_OBSERVE.contains("LifecyclePhase::Progress"));
    assert!(CONTENT_OBSERVE.contains("publish_reserved("));
    assert!(DESKTOP_LIFECYCLE.contains("close_content();"));
    assert!(CONTENT_DEBUG.contains("subscribe_latest("));
    assert!(CONTENT_DEBUG.contains("subscribe_event::<ContentRefreshTerminal>"));
    assert!(CONTENT_ACTIONS.contains("subscribe_event::<ContentOperationTerminal>"));
}

#[test]
fn content_operations_reserve_terminal_delivery_in_the_system_lane() {
    assert!(CONTENT_OPERATIONS.contains("reserve(EventScope::System, Duration::ZERO)"));
    assert!(CONTENT_OPERATIONS.contains("publish_reserved("));
    assert!(!CONTENT_OPERATIONS.contains("EventScope::Root"));
}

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
        "host",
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
    assert!(CORE_BOOTSTRAP.contains("DesktopLifecycle::start()?"));
    assert!(HOST_ENTRY.contains("bootstrap::start(paths)?"));
    assert!(HOST_ENTRY.contains("axlauncher_frontend::run("));
    assert!(HOST_ENTRY.contains("std::process::ExitCode::FAILURE"));
    for source in [CORE_BOOTSTRAP, HOST_ENTRY] {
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
    assert!(!FRONTEND_LIB.contains("pub use axlauncher_core::WorkerImages"));
    assert!(!FRONTEND_LIB.contains("pub use axlauncher_core::observability"));
    assert!(!FRONTEND_LIB.contains("DesktopLifecycle::start"));
    assert!(!FRONTEND_LIB.contains("init_from_environment"));
    assert!(!FRONTEND_LIB.contains("images.dispatch"));
    assert!(HOST_ENTRY.contains("images.dispatch()"));
    assert!(HOST_ENTRY.contains("bootstrap::initialize_logging"));
}

#[test]
fn settings_commits_reserve_before_the_write_and_publish_after() {
    let (_, commit) = DESKTOP_SETTINGS
        .split_once("fn commit(")
        .expect("settings commit");
    let reserve = commit.find("self.reserve()").expect("event reservation");
    let write = commit.find("state::update_settings").expect("owner write");
    let publish = commit.find("publish_reserved(").expect("publication");
    assert!(reserve < write);
    assert!(write < publish);
    for source in [ENVIRONMENT_SETTINGS, SERVICE_SOURCES] {
        assert!(!source.contains("update_settings"));
        assert!(!source.contains("load_settings"));
        assert!(source.contains("settings_service"));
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

#[test]
fn event_payload_fields_are_credential_free() {
    let root = repository_root();
    let desktop = root.join("apps/core/src/desktop");
    let mut payloads = Vec::new();
    for_each_rust_file(&desktop, &mut |_, source| {
        payloads.extend(payload_names(source));
    });
    let mut definitions = HashMap::new();
    collect_type_definitions(&desktop, &mut definitions);
    collect_type_definitions(&root.join("apps/core/lib/src"), &mut definitions);
    let fields = reachable_fields(&payloads, &definitions);
    assert_fields_credential_free("desktop event payloads", &fields);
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

fn assert_fields_credential_free(origin: &str, fields: &[String]) {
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
            "{origin} field {field} exposes a credential"
        );
    }
}

fn payload_names(source: &str) -> Vec<String> {
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    file.items.iter().filter_map(payload_name).collect()
}

fn payload_name(item: &syn::Item) -> Option<String> {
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
}

fn collect_type_definitions(root: &Path, definitions: &mut HashMap<String, TypeInfo>) {
    for_each_rust_file(root, &mut |_, source| {
        let Ok(file) = syn::parse_file(source) else {
            return;
        };
        collect_definitions(&file, definitions);
    });
}

fn collect_definitions(file: &syn::File, definitions: &mut HashMap<String, TypeInfo>) {
    for item in &file.items {
        if let Some((name, info)) = definition(item) {
            definitions.insert(name, info);
        }
    }
}

fn definition(item: &syn::Item) -> Option<(String, TypeInfo)> {
    match item {
        syn::Item::Struct(item) => Some((item.ident.to_string(), type_info(&item.fields))),
        syn::Item::Enum(item) => Some((item.ident.to_string(), enum_info(&item.variants))),
        _ => None,
    }
}

#[derive(Default)]
struct TypeInfo {
    fields: Vec<String>,
    related: Vec<String>,
}

fn enum_info(variants: &syn::punctuated::Punctuated<syn::Variant, syn::Token![,]>) -> TypeInfo {
    let mut info = TypeInfo::default();
    for variant in variants {
        merge_type_info(&mut info, &type_info(&variant.fields));
    }
    info
}

fn type_info(fields: &syn::Fields) -> TypeInfo {
    let mut info = TypeInfo::default();
    match fields {
        syn::Fields::Named(named) => named
            .named
            .iter()
            .for_each(|field| collect_field(field, &mut info)),
        syn::Fields::Unnamed(unnamed) => unnamed
            .unnamed
            .iter()
            .for_each(|field| collect_type_names(&field.ty, &mut info.related)),
        syn::Fields::Unit => {}
    }
    info
}

fn collect_field(field: &syn::Field, info: &mut TypeInfo) {
    if let Some(ident) = &field.ident {
        info.fields.push(ident.to_string());
    }
    collect_type_names(&field.ty, &mut info.related);
}

fn merge_type_info(target: &mut TypeInfo, source: &TypeInfo) {
    target.fields.extend(source.fields.iter().cloned());
    target.related.extend(source.related.iter().cloned());
}

fn collect_type_names(ty: &syn::Type, output: &mut Vec<String>) {
    match ty {
        syn::Type::Path(path) => collect_path_names(path, output),
        syn::Type::Reference(reference) => collect_type_names(&reference.elem, output),
        syn::Type::Paren(paren) => collect_type_names(&paren.elem, output),
        syn::Type::Group(group) => collect_type_names(&group.elem, output),
        syn::Type::Tuple(tuple) => tuple
            .elems
            .iter()
            .for_each(|ty| collect_type_names(ty, output)),
        syn::Type::Slice(slice) => collect_type_names(&slice.elem, output),
        syn::Type::Array(array) => collect_type_names(&array.elem, output),
        _ => {}
    }
}

fn collect_path_names(path: &syn::TypePath, output: &mut Vec<String>) {
    let Some(segment) = path.path.segments.last() else {
        return;
    };
    output.push(segment.ident.to_string());
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return;
    };
    arguments.args.iter().for_each(|argument| {
        if let syn::GenericArgument::Type(ty) = argument {
            collect_type_names(ty, output);
        }
    });
}

fn reachable_fields(payloads: &[String], definitions: &HashMap<String, TypeInfo>) -> Vec<String> {
    let mut pending: Vec<&str> = payloads.iter().map(String::as_str).collect();
    let mut seen = HashSet::new();
    let mut fields = Vec::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name.to_owned()) {
            continue;
        }
        let Some(info) = definitions.get(name) else {
            continue;
        };
        fields.extend(info.fields.iter().cloned());
        pending.extend(info.related.iter().map(String::as_str));
    }
    fields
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
