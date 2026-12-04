// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use axlauncher_minecraft_instances::{validate_root, validate_workspace};
use axlauncher_state::{SettingsChange, SettingsData, SettingsError};
use axlauncher_storage::{DataDir, DataPath, Directory};
use uuid::Uuid;

use super::MinecraftRoot;

#[derive(Debug, Clone)]
pub(super) enum RootChange {
    Workspace(Option<PathBuf>),
    Add(PathBuf),
    Remove(Uuid),
}

impl RootChange {
    /// Validates the paths against the same settings snapshot that will be written.
    pub(super) fn apply(
        self,
        paths: &DataDir,
        settings: &mut SettingsData,
    ) -> Result<Option<DataDir>, SettingsError> {
        match self {
            Self::Workspace(selected) => {
                set_workspace(paths.clone(), settings, selected.as_deref()).map(Some)
            }
            Self::Add(candidate) => {
                add_root(paths.clone(), settings, &candidate)?;
                Ok(None)
            }
            Self::Remove(id) => {
                settings.apply_change(SettingsChange::RemoveMinecraftRoot(id));
                Ok(None)
            }
        }
    }
}

fn add_root(
    mut paths: DataDir,
    settings: &mut SettingsData,
    candidate: &Path,
) -> Result<(), SettingsError> {
    paths
        .set_directory(Directory::Workspace, settings.workspace())
        .map_err(SettingsError::InvalidPreference)?;
    let registered = settings.minecraft_roots().map(MinecraftRoot::path);
    let path = validate_root(candidate, paths.path(DataPath::Workspace), registered)
        .map_err(SettingsError::InvalidPreference)?;
    settings.apply_change(SettingsChange::AddMinecraftRoot(MinecraftRoot::new(path)));
    Ok(())
}

fn set_workspace(
    mut paths: DataDir,
    settings: &mut SettingsData,
    selected: Option<&Path>,
) -> Result<DataDir, SettingsError> {
    paths
        .set_directory(Directory::Workspace, selected)
        .map_err(SettingsError::InvalidPreference)?;
    let workspace = paths.path(DataPath::Workspace);
    validate_workspace(
        workspace,
        settings.minecraft_roots().map(MinecraftRoot::path),
    )
    .map_err(SettingsError::InvalidPreference)?;
    settings.apply_change(SettingsChange::Workspace(
        selected.map(|_| workspace.to_path_buf()),
    ));
    Ok(paths)
}
