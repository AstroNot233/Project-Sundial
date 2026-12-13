// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Cargo metadata exposes the original package name even for renamed, optional
//! and target-specific dependencies that are inactive on the test host.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

const GUIDE: &str = include_str!("../../.agents/docs/crates.md");

#[path = "event_paths/dev_tools_graph.rs"]
mod dev_tools;
#[path = "event_paths/dependency_graph.rs"]
mod event_graph;

const WORKER_IMPLEMENTATIONS: [&str; 1] = ["axlauncher_accounts"];

#[derive(Deserialize)]
struct Workspace {
    packages: Vec<Package>,
    workspace_root: PathBuf,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
    features: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    kind: Option<String>,
    features: Vec<String>,
}

fn workspace() -> Workspace {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version=1",
            "--locked",
            "--no-deps",
            "--offline",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run cargo metadata");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("Cargo workspace metadata")
}

fn provider_contract(package: &str) -> bool {
    matches!(
        package,
        "axlauncher_spi" | "axlauncher_download_spi" | "axlauncher_network_spi"
    )
}

fn core_system(directory: &Path) -> bool {
    directory == Path::new("backend/workers/host")
        || directory.parent().is_some_and(|parent| {
            [
                "backend/contracts",
                "backend/owners",
                "backend/owners/content",
                "backend/owners/installation",
                "backend/owners/minecraft",
            ]
            .iter()
            .any(|root| parent == Path::new(root))
        })
}

fn permitted_edge(owner: &str, dependency: &str, target_dir: &Path) -> bool {
    scheduler_edge(owner, dependency) || core_edge(owner, dependency, target_dir)
}

fn scheduler_edge(owner: &str, dependency: &str) -> bool {
    match owner {
        "axlauncher_scheduler" => dependency == "axlauncher_event",
        "axlauncher_scheduler_backend" => {
            matches!(dependency, "axlauncher_event" | "axlauncher_scheduler")
        }
        "axlauncher_frontend" => dependency == "axlauncher_scheduler",
        "axlauncher_core" => dependency == "axlauncher_scheduler_backend",
        _ => false,
    }
}

#[path = "event_paths/content_boundaries.rs"]
mod content;
use content::instance_content_edge;

fn core_edge(owner: &str, dependency: &str, target_dir: &Path) -> bool {
    if let Some(required) = platform_dependency(owner) {
        return dependency == required;
    }
    match owner {
        "axlauncher_attributes"
        | "axlauncher_domain"
        | "axlauncher_event"
        | "axlauncher_install_marker"
        | "axlauncher_ui"
        | "axlauncher_policy_tests"
        | "axlauncher_storage_layout"
        | "axlauncher_network_spi" => false,
        "axlauncher_download_spi" => dependency == "axlauncher_network_spi",
        "axlauncher_content_index" | "axlauncher_content_names" | "axlauncher_instance_content" => {
            instance_content_edge(owner, dependency)
        }
        "axlauncher_spi" => matches!(dependency, "axlauncher_domain" | "axlauncher_network_spi"),
        "axlauncher_java_discovery" => {
            matches!(dependency, "axlauncher_launch" | "axlauncher_storage")
        }
        "axlauncher_content_catalog" => matches!(
            dependency,
            "axlauncher_network" | "axlauncher_network_spi" | "axlauncher_spi"
        ),
        "axlauncher_storage" => {
            matches!(dependency, "axlauncher_spi" | "axlauncher_storage_layout")
        }
        "axlauncher_core" => core_system(target_dir),
        "axlauncher_seed_map" => matches!(dependency, "axlauncher_storage" | "axlauncher_worker"),
        "axlauncher_content_render" => dependency == "axlauncher_ui",
        "axlauncher_lab" => matches!(
            dependency,
            "axlauncher_ui" | "axlauncher_core" | "axlauncher_i18n"
        ),
        "axlauncher_frontend" => matches!(
            dependency,
            "axlauncher_ui"
                | "axlauncher_core"
                | "axlauncher_content_render"
                | "axlauncher_i18n"
                | "axlauncher_lab"
        ),
        "axlauncher_modpack" => dependency == "axlauncher_domain" || provider_contract(dependency),
        "axlauncher_minecraft_instances" => minecraft_instances_edge(dependency),
        "axlauncher_mmc_convert" => event_graph::converter_edge(dependency),
        "axlauncher_host" => matches!(
            dependency,
            "axlauncher_core" | "axlauncher_frontend" | "axlauncher_worker"
        ),
        _ => implementation_edge(owner, dependency),
    }
}

fn minecraft_instances_edge(dependency: &str) -> bool {
    matches!(
        dependency,
        "axlauncher_domain" | "axlauncher_launch" | "axlauncher_mc_version" | "axlauncher_storage"
    )
}

fn platform_dependency(owner: &str) -> Option<&'static str> {
    matches!(
        owner,
        "axlauncher_platform_windows" | "axlauncher_platform_linux" | "axlauncher_platform_macos"
    )
    .then_some("axlauncher_host")
}

fn implementation_edge(owner: &str, dependency: &str) -> bool {
    match dependency {
        "axlauncher_domain" => true,
        contract if provider_contract(contract) => true,
        "axlauncher_storage" => matches!(
            owner,
            "axlauncher_download_engine"
                | "axlauncher_accounts"
                | "axlauncher_worker"
                | "axlauncher_install"
                | "axlauncher_install_runtime"
                | "axlauncher_state"
                | "axlauncher_launch"
        ),
        "axlauncher_crash_analysis" | "axlauncher_log_share" => false,
        "axlauncher_mod_metadata" => owner == "axlauncher_crash_analysis",
        "axlauncher_game_window" => owner == "axlauncher_launch",
        "axlauncher_launch" => {
            matches!(owner, "axlauncher_install" | "axlauncher_install_runtime")
        }
        "axlauncher_install" => {
            matches!(owner, "axlauncher_worker" | "axlauncher_install_runtime")
        }
        "axlauncher_loader" => owner == "axlauncher_install_runtime",
        "axlauncher_worker" => {
            matches!(
                owner,
                "axlauncher_accounts" | "axlauncher_download_engine" | "axlauncher_install_runtime"
            )
        }
        "axlauncher_mc_version" => owner == "axlauncher_loader",
        "axlauncher_network" => {
            matches!(
                owner,
                "axlauncher_download_engine"
                    | "axlauncher_install"
                    | "axlauncher_install_runtime"
                    | "axlauncher_accounts"
                    | "axlauncher_worker"
            )
        }
        "axlauncher_observability" => matches!(owner, "axlauncher_network" | "axlauncher_worker"),
        _ => false,
    }
}

fn resource_owners(dependency: &str) -> Option<&'static [&'static str]> {
    match dependency {
        "axlauncher_event" => None,
        "x11rb" => Some(&["axlauncher_game_window"]),
        "reqwest" => Some(&["axlauncher_network"]),
        "libloading" => Some(&["axlauncher_worker"]),
        "keyring" | "sysinfo" | "windows-registry" => Some(&["axlauncher_storage"]),
        "gpui-kit" => Some(&["axlauncher_ui"]),
        "rusqlite" => Some(&["axlauncher_content_index", "axlauncher_content_names"]),
        _ => None,
    }
}

fn dependency_allowed(owner: &str, name: &str, directory: Option<&Path>) -> bool {
    if name == "axlauncher_attributes" {
        return owner != "axlauncher_attributes";
    }
    if name == "axlauncher_event" {
        return matches!(
            owner,
            "axlauncher_core" | "axlauncher_scheduler" | "axlauncher_scheduler_backend"
        );
    }
    if matches!(
        name,
        "dirs" | "dirs-next" | "directories" | "directories-next"
    ) {
        return matches!(owner, "axlauncher_storage" | "axlauncher_storage_layout");
    }
    if let Some(owners) = resource_owners(name) {
        return owners.contains(&owner);
    }
    directory.is_none_or(|directory| permitted_edge(owner, name, directory))
}

#[test]
fn production_dependencies_respect_crate_boundaries() {
    let workspace = workspace();
    let directories: HashMap<_, _> = workspace
        .packages
        .iter()
        .map(|package| {
            let manifest = package
                .manifest_path
                .strip_prefix(&workspace.workspace_root)
                .expect("workspace member");
            (
                package.name.as_str(),
                manifest.parent().expect("crate directory"),
            )
        })
        .collect();

    for package in &workspace.packages {
        assert!(
            GUIDE.contains(&format!("`{}`", package.name)),
            "Document {} in .agents/docs/crates.md",
            package.name
        );
        for dependency in package
            .dependencies
            .iter()
            .filter(|dep| dep.kind.as_deref() != Some("dev"))
        {
            let name = dependency.name.as_str();
            let allowed = dependency_allowed(&package.name, name, directories.get(name).copied());
            assert!(
                allowed,
                "{} -> {} crosses a resource boundary. See .agents/docs/crates.md",
                package.name, dependency.name
            );
        }
    }
}

#[test]
fn direct_cargo_build_tracks_account_worker_sources() {
    let workspace = workspace();
    let build = include_str!("../../host/entry/build.rs");
    let mut pending = vec!["axlauncher_accounts"];
    let mut visited = std::collections::HashSet::new();
    while let Some(name) = pending.pop() {
        if !visited.insert(name) {
            continue;
        }
        let package = workspace
            .packages
            .iter()
            .find(|pkg| pkg.name == name)
            .unwrap();
        let directory = package.manifest_path.parent().unwrap();
        let relative = directory.strip_prefix(&workspace.workspace_root).unwrap();
        assert!(
            relative.ancestors().any(|input| {
                let path = input.to_string_lossy().replace('\\', "/");
                !path.is_empty() && build.contains(&format!("\"{path}\""))
            }),
            "The account image build does not track {}",
            relative.display()
        );
        pending.extend(
            package
                .dependencies
                .iter()
                .filter(|dep| dep.kind.as_deref() != Some("dev"))
                .filter(|dep| dep.name.starts_with("axlauncher_"))
                .map(|dep| dep.name.as_str()),
        );
    }
}

#[test]
fn the_frontend_does_not_link_modpack_acquisition() {
    let workspace = workspace();
    let frontend = workspace
        .packages
        .iter()
        .find(|package| package.name == "axlauncher_frontend")
        .expect("frontend package");
    assert!(
        frontend
            .dependencies
            .iter()
            .all(|dependency| dependency.name != "axlauncher_modpack"),
        "axlauncher_frontend -> axlauncher_modpack must go through axlauncher_core"
    );
}

#[test]
fn production_crates_do_not_link_worker_implementations() {
    let workspace = workspace();
    for package in &workspace.packages {
        // The standalone converter injects the installation and download
        // implementations directly; it is the documented tool exception.
        if WORKER_IMPLEMENTATIONS.contains(&package.name.as_str())
            || matches!(
                package.name.as_str(),
                "axlauncher_mmc_convert" | "axlauncher_policy_tests"
            )
        {
            continue;
        }
        for dependency in package
            .dependencies
            .iter()
            .filter(|dependency| dependency.kind.as_deref() != Some("dev"))
        {
            assert!(
                !WORKER_IMPLEMENTATIONS.contains(&dependency.name.as_str()),
                "{} -> {} links a worker implementation",
                package.name,
                dependency.name
            );
        }
    }
}

#[test]
fn the_frontend_cannot_link_the_backend_scheduler() {
    let workspace = workspace();
    let frontend = workspace
        .packages
        .iter()
        .find(|package| package.name == "axlauncher_frontend")
        .expect("frontend package");
    for dependency in frontend
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind.as_deref() != Some("dev"))
    {
        assert_ne!(
            dependency.name, "axlauncher_scheduler_backend",
            "axlauncher_frontend -> axlauncher_scheduler_backend is forbidden"
        );
        assert_ne!(
            dependency.name, "axlauncher_event",
            "frontend event access must go through core subscriptions"
        );
    }
}
