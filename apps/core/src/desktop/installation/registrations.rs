// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_minecraft_instances::{validate_root, validate_workspace};
use axlauncher_state::{
    MinecraftRoot, SettingsChange, SettingsData, SettingsError, update_settings,
};
use axlauncher_storage::{DataDir, DataPath, Directory};
use uuid::Uuid;

/// Settings for the workspace and its registered Minecraft directories.
pub struct RootSettings<'a>(&'a DataDir);

impl<'a> RootSettings<'a> {
    pub fn new(data: &'a DataDir) -> Self {
        Self(data)
    }

    /// One new root validated against the registrations on disk.
    pub fn register(&self, candidate: &Path) -> Result<SettingsData, SettingsError> {
        let mut paths = self.0.clone();
        update_settings(self.0.path(DataPath::Root), |settings| {
            paths
                .set_directory(Directory::Workspace, settings.workspace())
                .map_err(SettingsError::InvalidPreference)?;
            let workspace = paths.path(DataPath::Workspace);
            let registered = settings.minecraft_roots().map(MinecraftRoot::path);
            let path = validate_root(candidate, workspace, registered)
                .map_err(SettingsError::InvalidPreference)?;
            settings.apply_change(SettingsChange::AddMinecraftRoot(MinecraftRoot::new(path)));
            Ok(())
        })
    }

    /// An unregistered root's files remain available to the game and other launchers.
    pub fn remove(&self, id: Uuid) -> Result<SettingsData, SettingsError> {
        update_settings(self.0.path(DataPath::Root), |settings| {
            settings.apply_change(SettingsChange::RemoveMinecraftRoot(id));
            Ok(())
        })
    }

    /// The selected workspace and its committed settings snapshot.
    pub fn set_workspace(
        &self,
        selected: Option<&Path>,
    ) -> Result<(DataDir, SettingsData), SettingsError> {
        let mut paths = self.0.clone();
        paths
            .set_directory(Directory::Workspace, selected)
            .map_err(SettingsError::InvalidPreference)?;
        let workspace = paths.path(DataPath::Workspace);
        let updated = update_settings(paths.path(DataPath::Root), |settings| {
            validate_workspace(
                workspace,
                settings.minecraft_roots().map(MinecraftRoot::path),
            )
            .map_err(SettingsError::InvalidPreference)?;
            settings.apply_change(SettingsChange::Workspace(
                selected.map(|_| workspace.to_path_buf()),
            ));
            Ok(())
        })?;
        Ok((paths, updated))
    }
}
