//! Desktop scheduling and events stay out of converter and worker dependency graphs.

use std::collections::HashSet;

use super::workspace;

pub(super) fn converter_edge(dependency: &str) -> bool {
    matches!(
        dependency,
        "axlauncher_download_engine"
            | "axlauncher_install"
            | "axlauncher_install_runtime"
            | "axlauncher_launch"
            | "axlauncher_loader"
            | "axlauncher_modpack"
            | "axlauncher_network"
            | "axlauncher_spi"
            | "axlauncher_state"
            | "axlauncher_storage"
    )
}

#[test]
fn the_converter_cannot_pull_in_the_desktop_or_event_bus() {
    let workspace = workspace();
    let mut remaining = vec!["axlauncher_mmc_convert"];
    let mut visited = HashSet::new();
    while let Some(name) = remaining.pop() {
        if !visited.insert(name) {
            continue;
        }
        assert!(
            !matches!(
                name,
                "axlauncher_core"
                    | "axlauncher_event"
                    | "axlauncher_frontend"
                    | "axlauncher_host"
                    | "axlauncher_ui"
                    | "axlauncher_scheduler"
                    | "axlauncher_scheduler_backend"
                    | "gpui-kit"
                    | "gpui-pre"
            ) && !name.starts_with("axlauncher_platform_"),
            "mmc-convert must not pull in {name}"
        );
        if let Some(package) = workspace
            .packages
            .iter()
            .find(|package| package.name == name)
        {
            remaining.extend(
                package
                    .dependencies
                    .iter()
                    .filter(|dep| dep.kind.as_deref() != Some("dev"))
                    .map(|dep| dep.name.as_str()),
            );
        }
    }
}

#[test]
fn only_core_links_the_event_crate_in_production() {
    let workspace = workspace();
    for package in &workspace.packages {
        if matches!(
            package.name.as_str(),
            "axlauncher_event"
                | "axlauncher_core"
                | "axlauncher_scheduler"
                | "axlauncher_scheduler_backend"
                | "axlauncher_policy_tests"
        ) {
            continue;
        }
        for dependency in package
            .dependencies
            .iter()
            .filter(|dependency| dependency.kind.as_deref() != Some("dev"))
        {
            assert_ne!(
                dependency.name, "axlauncher_event",
                "{} -> axlauncher_event must stay inside Core",
                package.name
            );
        }
    }
}
