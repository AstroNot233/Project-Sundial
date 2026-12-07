// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use axlauncher_minecraft_instances::{validate_root, validate_workspace};
use axlauncher_state::locations::{
    Locations, LocationsError, WorkspaceAction, WorkspaceChange, WorkspaceStage,
};
use axlauncher_storage::{DataDir, DataPath, Directory, Document, RunMode};
use uuid::Uuid;

use super::MinecraftRoot;

#[derive(Debug, Clone)]
pub(super) enum RootChange {
    Workspace(Option<PathBuf>),
    Add(PathBuf),
    Remove(Uuid),
    CancelWorkspace,
}

impl RootChange {
    /// Validates root changes against the locations protected by the writer lock.
    pub(super) fn apply(
        self,
        paths: DataDir,
        locations: &mut Locations,
    ) -> Result<(), LocationsError> {
        match self {
            Self::Workspace(selected) => request_workspace(&paths, locations, selected)?,
            Self::Add(candidate) => {
                let path = add_root(paths, locations, &candidate)?;
                locations.add_minecraft_root(MinecraftRoot::new(path));
            }
            Self::Remove(id) => locations.remove_minecraft_root(id),
            Self::CancelWorkspace => {
                locations.change_workspace(WorkspaceChange::Cancel);
            }
        }
        Ok(())
    }
}

fn request_workspace(
    paths: &DataDir,
    locations: &mut Locations,
    selected: Option<PathBuf>,
) -> Result<(), LocationsError> {
    if paths.mode() != RunMode::Installed {
        return Err(LocationsError::FixedWorkspace {
            path: paths.document(Document::Locations),
        });
    }
    if locations
        .pending_workspace()
        .is_some_and(|pending| pending.stage() == WorkspaceStage::Cleanup)
    {
        return Err(invalid_location(
            "Restart to finish cleaning up the previous workspace before choosing another location.",
        ));
    }
    let from = locations
        .workspace()
        .unwrap_or(paths.path(DataPath::DefaultWorkspace))
        .to_owned();
    let default = paths.path(DataPath::DefaultWorkspace);
    let use_default = selected.is_none();
    let to = match selected.as_deref() {
        Some(selected) => workspace_target(paths, selected)?,
        None => default.to_owned(),
    };
    if from == to {
        locations.change_workspace(WorkspaceChange::Cancel);
        if use_default {
            locations.set_workspace(None);
        }
        return Ok(());
    }
    if from.starts_with(&to) || to.starts_with(&from) {
        return Err(invalid_location("Workspace paths must be separate."));
    }
    validate_target(paths, locations, &to)?;
    let destination = axlauncher_storage::workspace_destination(&to)?;
    if matches!(destination, axlauncher_storage::WorkspaceDestination::Move) {
        axlauncher_storage::check_workspace_destination_writable(&to)?;
    }
    let action = match destination {
        axlauncher_storage::WorkspaceDestination::Move if !use_default || from.is_dir() => {
            WorkspaceAction::Move
        }
        _ => WorkspaceAction::Switch,
    };
    locations.change_workspace(WorkspaceChange::Request { from, to, action });
    Ok(())
}

fn workspace_target(paths: &DataDir, selected: &Path) -> Result<PathBuf, LocationsError> {
    let mut candidate = paths.clone();
    candidate.set_directory(Directory::Workspace, Some(selected))?;
    let target = candidate.path(DataPath::Workspace).to_owned();
    Ok(if target.exists() {
        axlauncher_storage::canonical_game_path(&target)?
    } else {
        target
    })
}

fn validate_target(
    paths: &DataDir,
    locations: &Locations,
    target: &Path,
) -> Result<(), LocationsError> {
    let mut candidate = paths.clone();
    candidate.set_directory(Directory::Workspace, Some(target))?;
    validate_workspace(
        &candidate,
        target != paths.path(DataPath::DefaultWorkspace),
        locations.minecraft_roots().map(MinecraftRoot::path),
    )?;
    Ok(())
}

fn add_root(
    paths: DataDir,
    locations: &Locations,
    candidate: &Path,
) -> Result<PathBuf, LocationsError> {
    let registered = locations
        .minecraft_roots()
        .map(MinecraftRoot::path)
        .collect::<Vec<_>>();
    let path = validate_root(candidate, &paths, registered.iter().copied())?;
    if let Some(pending) = locations.pending_workspace() {
        let mut destination = paths;
        let reserved = match pending.stage() {
            WorkspaceStage::Requested => pending.to(),
            WorkspaceStage::Cleanup => pending.from(),
        };
        destination.set_directory(Directory::Workspace, Some(reserved))?;
        validate_root(&path, &destination, registered.iter().copied())?;
    }
    Ok(path)
}

fn invalid_location(message: &str) -> LocationsError {
    LocationsError::InvalidLocation(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        message,
    ))
}
