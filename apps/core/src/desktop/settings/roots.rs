// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_minecraft_instances::{validate_root, validate_workspace};
use axlauncher_state::{SettingsChange, SettingsError};
use axlauncher_storage::{DataDir, DataPath, Directory};
use uuid::Uuid;

use super::{
    DesktopSettings, MinecraftRoot, SettingsChangeView, SettingsCommandError, SettingsSnapshot,
};

/// Commands that validate and commit workspace and Minecraft root preferences.
pub struct RootSettings<'a>(&'a DesktopSettings);

impl<'a> RootSettings<'a> {
    pub(super) fn new(settings: &'a DesktopSettings) -> Self {
        Self(settings)
    }

    /// Registers a Minecraft root after validating it against the latest settings.
    pub fn register_minecraft_root(
        &self,
        candidate: &Path,
    ) -> Result<SettingsSnapshot, SettingsCommandError> {
        let mut paths = self.0.data.clone();
        self.0
            .commit_validated(SettingsChangeView::MinecraftRoots, |settings| {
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

    /// Removes a root registration and leaves its files in place.
    pub fn remove_minecraft_root(
        &self,
        id: Uuid,
    ) -> Result<SettingsSnapshot, SettingsCommandError> {
        self.0
            .commit(SettingsChangeView::MinecraftRoots, |settings| {
                settings.apply_change(SettingsChange::RemoveMinecraftRoot(id));
            })
    }

    /// Commits the workspace selection and returns its resolved paths.
    pub fn set_workspace(
        &self,
        selected: Option<&Path>,
    ) -> Result<(DataDir, SettingsSnapshot), SettingsCommandError> {
        let mut paths = self.0.data.clone();
        paths
            .set_directory(Directory::Workspace, selected)
            .map_err(SettingsError::InvalidPreference)?;
        let workspace = paths.path(DataPath::Workspace);
        let preference = selected.map(|_| workspace.to_path_buf());
        let updated = self.0.commit_validated(
            SettingsChangeView::Workspace(preference.clone()),
            |settings| {
                validate_workspace(
                    workspace,
                    settings.minecraft_roots().map(MinecraftRoot::path),
                )
                .map_err(SettingsError::InvalidPreference)?;
                settings.apply_change(SettingsChange::Workspace(preference));
                Ok(())
            },
        )?;
        Ok((paths, updated))
    }
}
