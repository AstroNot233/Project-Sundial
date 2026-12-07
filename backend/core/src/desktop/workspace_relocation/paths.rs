// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{fs::File, path::Path};

use axlauncher_state::locations::{
    LocationsError, PendingWorkspace, WorkspaceChange, update_locations,
};
use axlauncher_storage::{DataDir, DataPath, Directory, Document, RunMode, WorkspaceAccess};

/// Holds shared workspace access while an operation uses the saved location.
pub(in crate::desktop) fn lock_active_workspace(data: &DataDir) -> Result<Option<File>, String> {
    if data.mode() != RunMode::Installed {
        return Ok(None);
    }
    let guard = axlauncher_storage::lock_workspace(data, WorkspaceAccess::Shared)
        .map_err(|error| format!("Workspace is in use: {error}"))?;
    let locations =
        axlauncher_state::locations::load_locations(data).map_err(|error| error.to_string())?;
    let active = locations
        .workspace()
        .unwrap_or(data.path(DataPath::DefaultWorkspace));
    if active != data.path(DataPath::Workspace) {
        return Err(
            "The workspace has changed. Restart the launcher to use the new location.".into(),
        );
    }
    Ok(Some(guard))
}

pub(super) fn validate_move_paths(
    data: &DataDir,
    pending: &PendingWorkspace,
    locations: &axlauncher_state::locations::Locations,
) -> Result<(), LocationsError> {
    let mut source = data.clone();
    source.set_directory(Directory::Workspace, Some(pending.from()))?;
    let registered = locations
        .minecraft_roots()
        .map(axlauncher_state::MinecraftRoot::path);
    axlauncher_minecraft_instances::validate_workspace(
        &source,
        pending.from() != data.path(DataPath::DefaultWorkspace),
        registered.chain([pending.to()]),
    )?;
    Ok(())
}

pub(super) fn rebase_java_paths(
    data: &DataDir,
    from: &Path,
    to: &Path,
) -> Result<(), axlauncher_state::javas::JavasError> {
    axlauncher_state::javas::update(data, |catalog| {
        catalog.relocate_paths(|path, _| axlauncher_storage::rebase(path, from, to));
    })
}

pub(in crate::desktop) fn apply_switch(
    data: &DataDir,
    pending: &PendingWorkspace,
) -> Result<(), LocationsError> {
    let use_default = pending.to() == data.path(DataPath::DefaultWorkspace);
    update_locations(data, |locations| {
        if locations.pending_workspace() != Some(pending) {
            return Err(LocationsError::InvalidPending {
                path: data.document(Document::Locations),
            });
        }
        validate_pending_destination(data, pending, locations)?;
        let destination = axlauncher_storage::workspace_destination(pending.to())?;
        if use_default {
            axlauncher_storage::prepare_workspace(&mut data.clone(), None)?;
        } else if matches!(destination, axlauncher_storage::WorkspaceDestination::Move) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "The selected workspace is unavailable.",
            )
            .into());
        }
        locations.change_workspace(WorkspaceChange::ApplySwitch);
        if use_default {
            locations.set_workspace(None);
        }
        Ok(())
    })?;
    Ok(())
}

pub(super) fn validate_pending_destination(
    data: &DataDir,
    pending: &PendingWorkspace,
    locations: &axlauncher_state::locations::Locations,
) -> Result<(), LocationsError> {
    let mut target = data.clone();
    target.set_directory(Directory::Workspace, Some(pending.to()))?;
    axlauncher_minecraft_instances::validate_workspace(
        &target,
        target.path(DataPath::Workspace) != data.path(DataPath::DefaultWorkspace),
        locations
            .minecraft_roots()
            .map(axlauncher_state::MinecraftRoot::path),
    )?;
    Ok(())
}
