// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::{DataDir, DataPath, canonical_game_path};
use std::io;
use std::path::{Component, Path, PathBuf};

/// The physical registration path when it is separate from every other root.
pub fn validate_root<'root>(
    candidate: &Path,
    data: &DataDir,
    registered: impl IntoIterator<Item = &'root Path>,
) -> io::Result<PathBuf> {
    let candidate = canonical_game_path(candidate)?;
    if !candidate.is_dir() {
        return Err(root_error(&candidate, "Expected a directory"));
    }
    require_separate_roots(&candidate, [data.identity(), data.path(DataPath::Cache)])?;
    require_disjoint(
        &candidate,
        &resolve_ancestors(data.path(DataPath::Workspace))?,
    )?;
    require_separate_roots(&candidate, registered)?;
    Ok(candidate)
}

/// A workspace may be created later, and it must stay outside each Minecraft tree.
pub fn validate_workspace<'root>(
    data: &DataDir,
    custom: bool,
    registered: impl IntoIterator<Item = &'root Path>,
) -> io::Result<()> {
    let workspace = resolve_ancestors(data.path(DataPath::Workspace))?;
    if custom {
        require_separate_roots(&workspace, [data.identity(), data.path(DataPath::Cache)])?;
    }
    require_separate_roots(&workspace, registered)
}

fn require_separate_roots<'root>(
    candidate: &Path,
    registered: impl IntoIterator<Item = &'root Path>,
) -> io::Result<()> {
    for existing in registered {
        // Registrations keep their physical absolute paths when a drive is disconnected.
        let existing = resolve_ancestors(existing).or_else(|_| std::path::absolute(existing))?;
        require_disjoint(candidate, &existing)?;
    }
    Ok(())
}

fn require_disjoint(candidate: &Path, existing: &Path) -> io::Result<()> {
    if candidate.starts_with(existing) || existing.starts_with(candidate) {
        return Err(root_error(
            candidate,
            &format!("Overlaps {}", existing.display()),
        ));
    }
    Ok(())
}

fn resolve_ancestors(path: &Path) -> io::Result<PathBuf> {
    let mut path = std::path::absolute(path)?;
    let mut missing = Vec::new();
    loop {
        match canonical_game_path(&path) {
            Ok(mut canonical) => {
                canonical.extend(missing.into_iter().rev());
                return Ok(canonical);
            }
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    && path.components().next_back() == Some(Component::ParentDir) =>
            {
                return Err(root_error(
                    &path,
                    "Cannot resolve parent of a missing directory",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let name = path.file_name().ok_or(error)?;
                missing.push(name.to_os_string());
                path.pop();
            }
            Err(error) => return Err(error),
        }
    }
}

fn root_error(path: &Path, reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{reason}: {}", path.display()),
    )
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/minecraft_instances/src/root.rs"]
mod tests;
