// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The functional module vocabulary shared by file routing and retention.

/// The one-level functional directories the file sink may create.
///
/// Every name here is a launcher system or application layer, not a host
/// directory. The cleaner uses the same list as its scan allowlist.
pub const KNOWN_LOG_MODULES: &[&str] = &[
    "accounts",
    "app",
    "content",
    "downloads",
    "event",
    "install",
    "java",
    "launch",
    "network",
    "settings",
    "storage",
    "ui",
    "worker",
];

/// Keeps a worker kind usable as one file-name component on every platform.
pub(crate) const MAX_WORKER_KIND_LENGTH: usize = 48;

/// True for a nonempty lowercase worker kind with no path separators.
pub(crate) fn valid_worker_kind(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= MAX_WORKER_KIND_LENGTH
        && kind.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

/// The directory for a tracing target.
///
/// The first path component selects a functional module. Third-party crates
/// and unclassified launcher targets fall back to `app`, so a new crate never
/// invents an unreviewed directory name.
pub fn route_module(target: &str) -> &'static str {
    let head = target
        .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
        .find(|segment| !segment.is_empty())
        .unwrap_or_default();
    if let Some(module) = KNOWN_LOG_MODULES.iter().find(|module| **module == head) {
        return module;
    }
    match head {
        "axlauncher" => "app",
        "axlauncher_core"
        | "axlauncher_domain"
        | "axlauncher_observability"
        | "axlauncher_spi"
        | "axlauncher_scheduler"
        | "axlauncher_telemetry" => "app",
        "axlauncher_platform_linux"
        | "axlauncher_platform_macos"
        | "axlauncher_platform_windows"
        | "axlauncher_mmc_convert" => "app",
        "axlauncher_ui" | "axlauncher_frontend" | "axlauncher_content_render" => "ui",
        "axlauncher_event" => "event",
        "axlauncher_state" | "axlauncher_storage" | "axlauncher_storage_layout" => "storage",
        "axlauncher_accounts" => "accounts",
        "axlauncher_download_engine" | "axlauncher_download_spi" => "downloads",
        "axlauncher_install"
        | "axlauncher_install_runtime"
        | "axlauncher_loader"
        | "axlauncher_mc_version"
        | "axlauncher_modpack" => "install",
        "axlauncher_launch" => "launch",
        "axlauncher_java_discovery" => "java",
        "axlauncher_instance_settings" => "settings",
        "axlauncher_content"
        | "axlauncher_content_catalog"
        | "axlauncher_mod_metadata"
        | "axlauncher_modrinth"
        | "axlauncher_resources" => "content",
        "axlauncher_network" | "axlauncher_network_spi" => "network",
        "axlauncher_worker" => "worker",
        _ => "app",
    }
}
