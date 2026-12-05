// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use axlauncher_minecraft_instances::validate_root;
use axlauncher_state::{SettingsChange, SettingsData, SettingsError};
use axlauncher_storage::{DataDir, DataPath};
use uuid::Uuid;

use super::MinecraftRoot;

#[derive(Debug, Clone)]
pub(super) enum RootChange {
    Add(PathBuf),
    Remove(Uuid),
}

impl RootChange {
    /// Validates the paths against the same settings snapshot that will be written.
    pub(super) fn apply(
        self,
        paths: &DataDir,
        settings: &mut SettingsData,
    ) -> Result<(), SettingsError> {
        match self {
            Self::Add(candidate) => add_root(paths, settings, &candidate),
            Self::Remove(id) => {
                settings.apply_change(SettingsChange::RemoveMinecraftRoot(id));
                Ok(())
            }
        }
    }
}

fn add_root(
    paths: &DataDir,
    settings: &mut SettingsData,
    candidate: &Path,
) -> Result<(), SettingsError> {
    let registered = settings
        .minecraft_roots()
        .map(MinecraftRoot::path)
        .chain([paths.game().root()]);
    let path = validate_root(candidate, paths.path(DataPath::Workspace), registered)
        .map_err(SettingsError::InvalidPreference)?;
    settings.apply_change(SettingsChange::AddMinecraftRoot(MinecraftRoot::new(path)));
    Ok(())
}
