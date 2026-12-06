// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Local resource discovery by directory and file name.

use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use axlauncher_storage::ManagedFile;

pub use axlauncher_domain::ResourceKind;

use super::is_link;

pub(super) fn relative_path(path: &str) -> bool {
    !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && !part.ends_with(['.', ' ']))
}

const RESOURCE_KINDS: [ResourceKind; 7] = [
    ResourceKind::Mod,
    ResourceKind::ResourcePack,
    ResourceKind::ShaderPack,
    ResourceKind::DataPack,
    ResourceKind::Schematic,
    ResourceKind::World,
    ResourceKind::Screenshot,
];
pub(super) const MODS_FOLDER: &str = "mods";
pub(super) const RESOURCE_PACKS_FOLDER: &str = "resourcepacks";
pub(super) const SHADER_PACKS_FOLDER: &str = "shaderpacks";
const DISABLED_SUFFIX: &str = ".disabled";

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Resource {
    pub relative_path: String,
    pub kind: ResourceKind,
    pub size_bytes: Option<u64>,
    pub modified: Option<SystemTime>,
    /// The suffix-derived state for content archives and schematics.
    pub enabled: Option<bool>,
}

/// A toggleable resource's current state and path in the opposite state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToggleState {
    pub enabled: bool,
    pub counterpart: String,
}

/// The file-name toggle for a resource path relative to the game directory.
pub fn toggle_state(kind: ResourceKind, path: &str) -> Option<ToggleState> {
    let base_path = toggle_base_path(kind, path)?;
    let enabled = base_path == path;
    let counterpart = if enabled {
        format!("{path}{DISABLED_SUFFIX}")
    } else {
        base_path.to_owned()
    };
    Some(ToggleState {
        enabled,
        counterpart,
    })
}

/// The current local inventory, with paths relative to the game directory.
///
/// Only schematics recurse. World entries come from `level.dat` and screenshots
/// from PNG files. The scan uses filesystem metadata without opening archives.
pub fn scan_resources(root: &Path) -> io::Result<Vec<Resource>> {
    scan_inventory(root, RESOURCE_KINDS)
}

/// Classifies a cached relative path using the indexed archive locations.
pub fn content_kind(path: &str) -> Option<ResourceKind> {
    let (parent, _) = path.rsplit_once('/')?;
    let kind = match parent {
        MODS_FOLDER => ResourceKind::Mod,
        RESOURCE_PACKS_FOLDER => ResourceKind::ResourcePack,
        SHADER_PACKS_FOLDER => ResourceKind::ShaderPack,
        "datapacks" => ResourceKind::DataPack,
        _ => {
            let world = parent.strip_prefix("saves/")?.strip_suffix("/datapacks")?;
            if world.is_empty() || world.contains('/') {
                return None;
            }
            ResourceKind::DataPack
        }
    };
    toggle_base_path(kind, path)?;
    Some(kind)
}

/// The sorted local inventory for one resource kind.
pub fn scan_kind(root: &Path, kind: ResourceKind) -> io::Result<Vec<Resource>> {
    scan_inventory(root, [kind])
}

pub(super) fn scan_content_folder(
    directory: &Path,
    folder: &str,
    kind: ResourceKind,
) -> io::Result<Vec<Resource>> {
    let mut entries = Vec::new();
    visit(directory, |entry, metadata| {
        collect_entry(
            folder,
            kind,
            &entry,
            &metadata,
            &mut Vec::new(),
            &mut entries,
        );
        Ok(())
    })?;
    entries.sort_unstable_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(entries)
}

/// Local save directories eligible for a data pack installation.
pub fn data_pack_worlds(root: &Path) -> io::Result<Vec<String>> {
    Ok(scan_kind(root, ResourceKind::World)?
        .into_iter()
        .filter_map(|entry| {
            entry
                .relative_path
                .strip_prefix("saves/")
                .map(str::to_owned)
        })
        .filter(|name| axlauncher_domain::is_portable_directory_name(name))
        .collect())
}

fn scan_inventory(
    root: &Path,
    kinds: impl IntoIterator<Item = ResourceKind>,
) -> io::Result<Vec<Resource>> {
    let metadata = fs::symlink_metadata(root)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "invalid resource root",
        ));
    }
    let mut resources = Vec::new();
    for kind in kinds {
        collect_kind(root, kind, &mut resources)?;
    }
    resources.sort_unstable_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(resources)
}

fn collect_kind(root: &Path, kind: ResourceKind, resources: &mut Vec<Resource>) -> io::Result<()> {
    let folder = match kind {
        ResourceKind::Mod => MODS_FOLDER,
        ResourceKind::ResourcePack => RESOURCE_PACKS_FOLDER,
        ResourceKind::ShaderPack => SHADER_PACKS_FOLDER,
        ResourceKind::DataPack => "datapacks",
        ResourceKind::Schematic => "schematics",
        ResourceKind::World => return scan_saves(root, kind, resources),
        ResourceKind::Screenshot => "screenshots",
    };
    scan_folder(root, folder, kind, resources)?;
    if kind == ResourceKind::DataPack {
        skip_unreadable(scan_saves(root, kind, resources))?;
    }
    Ok(())
}

/// Counts the enabled archives that Minecraft can load from this instance.
pub fn count_enabled_mods(root: &Path) -> io::Result<usize> {
    let mut count = 0;
    visit(&ManagedFile::InstanceMods.path(root), |entry, metadata| {
        if metadata.is_file()
            && entry
                .file_name()
                .to_str()
                .and_then(|name| resource_state(ResourceKind::Mod, name))
                == Some(Some(true))
        {
            count += 1;
        }
        Ok(())
    })?;
    Ok(count)
}

fn scan_folder(
    root: &Path,
    folder: &str,
    kind: ResourceKind,
    resources: &mut Vec<Resource>,
) -> io::Result<()> {
    let mut pending = vec![folder.to_owned()];
    while let Some(folder) = pending.pop() {
        let directory = if kind == ResourceKind::Mod {
            ManagedFile::InstanceMods.path(root)
        } else {
            root.join(&folder)
        };
        visit(&directory, |entry, metadata| {
            collect_entry(&folder, kind, &entry, &metadata, &mut pending, resources);
            Ok(())
        })?;
    }
    Ok(())
}

fn collect_entry(
    folder: &str,
    kind: ResourceKind,
    entry: &fs::DirEntry,
    metadata: &fs::Metadata,
    pending: &mut Vec<String>,
    resources: &mut Vec<Resource>,
) {
    let Ok(name) = entry.file_name().into_string() else {
        return;
    };
    let relative_path = format!("{folder}/{name}");
    if metadata.is_dir() && kind == ResourceKind::Schematic {
        pending.push(relative_path);
    } else if metadata.is_file()
        && let Some(enabled) = resource_state(kind, &name)
    {
        resources.push(Resource {
            relative_path,
            kind,
            size_bytes: Some(metadata.len()),
            modified: metadata.modified().ok(),
            enabled,
        });
    }
}

fn scan_saves(root: &Path, kind: ResourceKind, resources: &mut Vec<Resource>) -> io::Result<()> {
    visit(&ManagedFile::InstanceSaves.path(root), |entry, metadata| {
        let Some(name) = entry
            .file_name()
            .into_string()
            .ok()
            .filter(|_| metadata.is_dir())
        else {
            return Ok(());
        };
        let relative_path = format!("saves/{name}");
        if kind == ResourceKind::DataPack {
            return skip_unreadable(scan_folder(
                root,
                &format!("{relative_path}/datapacks"),
                kind,
                resources,
            ));
        }
        let level = ManagedFile::WorldMarker.path(&entry.path());
        if fs::symlink_metadata(level)
            .is_ok_and(|metadata| metadata.is_file() && !is_link(&metadata))
        {
            resources.push(Resource {
                relative_path,
                kind,
                size_bytes: None,
                modified: metadata.modified().ok(),
                enabled: None,
            });
        }
        Ok(())
    })
}

// Save-local data packs are optional to the inventory. Directories that the
// user cannot read must not prevent other content from being discovered.
fn skip_unreadable(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Ok(()),
        result => result,
    }
}

fn visit(
    directory: &Path,
    mut entry: impl FnMut(fs::DirEntry, fs::Metadata) -> io::Result<()>,
) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if !metadata.is_dir() || is_link(&metadata) {
        return Ok(());
    }
    for item in fs::read_dir(directory)? {
        let item = item?;
        match fs::symlink_metadata(item.path()) {
            Ok(metadata) if !is_link(&metadata) => entry(item, metadata)?,
            Ok(_) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn resource_state(kind: ResourceKind, name: &str) -> Option<Option<bool>> {
    if kind == ResourceKind::Screenshot {
        return has_extension(name, &["png"]).then_some(None);
    }
    toggle_base_path(kind, name).map(|base_name| Some(base_name == name))
}

fn toggle_base_path(kind: ResourceKind, path: &str) -> Option<&str> {
    let extensions: &[&str] = match kind {
        ResourceKind::Mod => &["jar"],
        ResourceKind::ResourcePack | ResourceKind::ShaderPack | ResourceKind::DataPack => &["zip"],
        ResourceKind::Schematic => &["litematic", "schematic", "schem", "nbt"],
        ResourceKind::World | ResourceKind::Screenshot => return None,
    };
    let base_path = match kind {
        ResourceKind::Mod => path.strip_suffix(DISABLED_SUFFIX).unwrap_or(path),
        _ => path.trim_end_matches(DISABLED_SUFFIX),
    };
    let base_name = base_path.rsplit('/').next()?;
    has_extension(base_name, extensions).then_some(base_path)
}

fn has_extension(name: &str, extensions: &[&str]) -> bool {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            extensions
                .iter()
                .any(|expected| ext.eq_ignore_ascii_case(expected))
        })
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/state/src/profile/resources.rs"]
mod tests;
