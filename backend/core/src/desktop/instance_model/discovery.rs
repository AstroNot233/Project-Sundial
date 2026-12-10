// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Reads instance roots and single workspace entries into the desktop model.

use std::path::Path;

use axlauncher_minecraft_instances as minecraft;
use axlauncher_state::{MinecraftRoot, profile};
use axlauncher_storage::{DataDir, DataPath, GameDir, GameLayout};

use super::{Instance, InstanceDirectorySnapshot, InstanceDiscovery, InstanceRoot};

/// Re-reads one workspace instance after an in-place profile commit.
pub(in crate::desktop) fn discover_workspace_entry(
    data: &DataDir,
    directory: &Path,
) -> Option<(Instance, InstanceDirectorySnapshot)> {
    let entry = profile::discover_directory(directory).ok()??;
    let instance = Instance::workspace(data, entry)?;
    Some((instance, read_snapshot(data, &InstanceRoot::Workspace)))
}

/// Discovers the workspace and registered roots supplied by the caller.
pub fn discover_roots(
    data: Option<&DataDir>,
    roots: impl IntoIterator<Item = InstanceRoot>,
) -> Vec<(InstanceRoot, InstanceDiscovery)> {
    let Some(data) = data else {
        return Vec::new();
    };
    roots
        .into_iter()
        .map(|root| {
            let discovery = discover_root(data, &root);
            (root, discovery)
        })
        .collect()
}

pub fn discover_root(data: &DataDir, root: &InstanceRoot) -> InstanceDiscovery {
    discover_with_directories(data, root, read_snapshot(data, root))
}

/// Scans a root when its instance metadata differs or is unavailable.
pub fn discover_changed_root(
    data: &DataDir,
    root: &InstanceRoot,
    previous: &InstanceDirectorySnapshot,
) -> Option<InstanceDiscovery> {
    let current = read_snapshot(data, root);
    (!current.matches(previous)).then(|| discover_with_directories(data, root, current))
}

pub(super) fn read_snapshot(data: &DataDir, root: &InstanceRoot) -> InstanceDirectorySnapshot {
    match root {
        InstanceRoot::Workspace => {
            InstanceDirectorySnapshot::workspace(data.path(DataPath::Profiles))
        }
        InstanceRoot::Minecraft(root) => {
            InstanceDirectorySnapshot::minecraft(&minecraft_tree(data, root))
        }
    }
}

fn discover_with_directories(
    data: &DataDir,
    root: &InstanceRoot,
    directory_snapshot: InstanceDirectorySnapshot,
) -> InstanceDiscovery {
    match root {
        InstanceRoot::Workspace => {
            let result = profile::discover(data.path(DataPath::Profiles));
            InstanceDiscovery {
                directory_snapshot,
                instances: result
                    .instances
                    .into_iter()
                    .filter_map(|entry| Instance::workspace(data, entry))
                    .collect(),
                issues: result
                    .issues
                    .into_iter()
                    .map(|issue| issue.to_string())
                    .collect(),
            }
        }
        InstanceRoot::Minecraft(root) => {
            let tree = minecraft_tree(data, root);
            match minecraft::discover(&tree) {
                Ok(discovery) => {
                    let (rows, mut issues) = discovery.into_parts();
                    issues.extend(rows.iter().flat_map(|entry| entry.issues().iter().cloned()));
                    let instances = rows
                        .into_iter()
                        .map(|entry| Instance::minecraft(root, &tree, entry))
                        .collect();
                    InstanceDiscovery {
                        instances,
                        issues,
                        directory_snapshot,
                    }
                }
                Err(error) => InstanceDiscovery {
                    directory_snapshot,
                    instances: Vec::new(),
                    issues: vec![format!("{}: {error}", root.path().display())],
                },
            }
        }
    }
}

pub(super) fn minecraft_tree(data: &DataDir, root: &MinecraftRoot) -> GameDir {
    GameDir::new(
        root.path(),
        GameLayout::Minecraft {
            launcher_cache: data.path(DataPath::Cache).to_path_buf(),
        },
    )
}
