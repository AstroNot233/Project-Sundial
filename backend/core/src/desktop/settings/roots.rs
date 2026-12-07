// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use axlauncher_minecraft_instances::{validate_root, validate_workspace};
use axlauncher_state::locations::{Locations, LocationsError};
use axlauncher_storage::{DataDir, DataPath, Directory, Document, RunMode};
use uuid::Uuid;

use super::MinecraftRoot;

#[derive(Debug, Clone)]
pub(super) enum RootChange {
    Workspace(Option<PathBuf>),
    Add(PathBuf),
    Remove(Uuid),
}

impl RootChange {
    /// Validates root changes against the locations protected by the writer lock.
    pub(super) fn apply(
        self,
        mut paths: DataDir,
        locations: &mut Locations,
    ) -> Result<DataDir, LocationsError> {
        let selected = match &self {
            Self::Workspace(selected) => {
                if paths.mode() != RunMode::Installed {
                    return Err(LocationsError::FixedWorkspace {
                        path: paths.document(Document::Locations),
                    });
                }
                selected.clone()
            }
            _ => locations.workspace().map(Path::to_owned),
        };
        paths.set_directory(Directory::Workspace, selected.as_deref())?;
        let workspace = paths.path(DataPath::Workspace);
        match self {
            Self::Workspace(_) => {
                validate_workspace(
                    &paths,
                    selected.is_some(),
                    locations.minecraft_roots().map(MinecraftRoot::path),
                )?;
                locations.set_workspace(selected.as_ref().map(|_| workspace.to_owned()));
            }
            Self::Add(candidate) => {
                let registered = locations.minecraft_roots().map(MinecraftRoot::path);
                let path = validate_root(&candidate, &paths, registered)?;
                locations.add_minecraft_root(MinecraftRoot::new(path));
            }
            Self::Remove(id) => locations.remove_minecraft_root(id),
        }
        paths.prepare_workspace(selected.as_ref().map(|_| workspace.to_owned()).as_deref())?;
        Ok(paths)
    }
}
