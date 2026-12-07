// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Workspace selection and native Minecraft root registrations.

use std::fs;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

use axlauncher_storage::{AtomicFile, DataDir, DataPath, Document, RunMode};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::MinecraftRoot;

const SCHEMA_VERSION: u32 = 1;

#[path = "locations/workspace.rs"]
mod workspace;
pub use workspace::{PendingWorkspace, WorkspaceAction, WorkspaceChange, WorkspaceStage};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Locations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<PathBuf>,
    #[serde(default)]
    minecraft_roots: Vec<MinecraftRoot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_root: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    previous_roots: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<PendingWorkspace>,
}

impl Locations {
    pub fn workspace(&self) -> Option<&Path> {
        self.workspace.as_deref()
    }

    pub fn set_workspace(&mut self, workspace: Option<PathBuf>) {
        self.workspace = workspace;
    }

    pub fn minecraft_roots(&self) -> impl ExactSizeIterator<Item = &MinecraftRoot> {
        self.minecraft_roots.iter()
    }

    pub fn add_minecraft_root(&mut self, root: MinecraftRoot) {
        self.minecraft_roots.push(root);
    }

    pub fn remove_minecraft_root(&mut self, id: Uuid) {
        self.minecraft_roots.retain(|root| root.id() != id);
    }

    fn set_last_root(&mut self, root: Option<PathBuf>) {
        self.last_root = root;
    }

    fn absolute_paths(&self) -> bool {
        self.workspace()
            .into_iter()
            .chain(self.last_root.as_deref())
            .chain(self.previous_roots.iter().map(PathBuf::as_path))
            .chain(self.minecraft_roots().map(MinecraftRoot::path))
            .all(Path::is_absolute)
    }
}

#[derive(Serialize, Deserialize)]
struct LocationsDocument {
    schema_version: u32,
    #[serde(flatten)]
    locations: Locations,
}

#[derive(Debug, Error)]
pub enum LocationsError {
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot parse {path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("{path} uses unsupported locations schema {found}")]
    RefusedSchema { path: PathBuf, found: u32 },
    #[error("{path} contains a workspace override for a fixed workspace")]
    FixedWorkspace { path: PathBuf },
    #[error("{path} contains a relative path")]
    RelativePath { path: PathBuf },
    #[error("{path} contains an invalid pending workspace change")]
    InvalidPending { path: PathBuf },
    #[error(transparent)]
    InvalidLocation(#[from] io::Error),
    #[error(transparent)]
    Java(#[from] crate::javas::JavasError),
}

/// Resolves registrations, creating an empty document on the first read.
pub fn load_locations(data: &DataDir) -> Result<Locations, LocationsError> {
    update_locations(data, |_| Ok(())).map(|write| write.locations)
}

/// Rebases paths carried by a moved portable launcher and records its current location.
pub fn prepare_portable(
    data: &DataDir,
    refresh_java: impl FnOnce(&DataDir, &[PathBuf]) -> Result<(), crate::javas::JavasError>,
    validate_root: impl Fn(&DataDir, &Path, Uuid, &[MinecraftRoot]) -> Option<PathBuf>,
) -> Result<Locations, LocationsError> {
    if data.mode() != RunMode::Portable {
        return load_locations(data);
    }
    let current = data.portable_root().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Could not determine the portable launcher directory.",
        )
    })?;
    let result = update_locations(data, |locations| {
        locations.previous_roots.retain(|path| path != current);
        if let Some(previous) = locations.last_root.as_ref().filter(|path| *path != current) {
            locations.previous_roots.retain(|path| path != previous);
            locations.previous_roots.push(previous.clone());
        }
        if !locations.previous_roots.is_empty() {
            refresh_java(data, &locations.previous_roots)?;
            relocate_roots(
                data,
                &locations.previous_roots,
                &mut locations.minecraft_roots,
                validate_root,
            );
        }
        locations.set_last_root(Some(current.to_owned()));
        Ok(())
    })?;
    Ok(result.locations)
}

fn relocate_roots(
    paths: &DataDir,
    previous: &[PathBuf],
    roots: &mut [MinecraftRoot],
    validate_root: impl Fn(&DataDir, &Path, Uuid, &[MinecraftRoot]) -> Option<PathBuf>,
) {
    let mut registered = roots.to_vec();
    for root in roots {
        let relocated = previous.iter().rev().find_map(|origin| {
            paths
                .relocate_portable(root.path(), origin)
                .and_then(|path| validate_root(paths, &path, root.id(), &registered))
        });
        if let Some(path) = relocated {
            *root = root.with_path(path);
            registered.push(root.clone());
        }
    }
}

pub struct LocationsWrite<T> {
    pub locations: Locations,
    pub output: T,
    pub changed: bool,
}

/// Reads, validates and writes locations under one writer lock.
pub fn update_locations<T>(
    data: &DataDir,
    edit: impl FnOnce(&mut Locations) -> Result<T, LocationsError>,
) -> Result<LocationsWrite<T>, LocationsError> {
    let path = data.document(Document::Locations);
    let write_error = |source| LocationsError::Write {
        path: path.clone(),
        source,
    };
    let _lock = data
        .lock_document(Document::Locations)
        .map_err(|error| write_error(error.into()))?;
    let previous = read(data, &path)?;
    let mut locations = previous.clone().unwrap_or_default();
    let output = edit(&mut locations)?;
    validate(data, &path, locations.workspace.is_some(), &locations)?;
    let changed = previous.as_ref() != Some(&locations);
    if changed {
        let document = LocationsDocument {
            schema_version: SCHEMA_VERSION,
            locations: locations.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&document)
            .map_err(|error| write_error(io::Error::other(error)))?;
        let mut staged = AtomicFile::new(&path).map_err(&write_error)?;
        staged.file().write_all(&bytes).map_err(&write_error)?;
        staged.commit_durable(&path).map_err(write_error)?;
    }
    Ok(LocationsWrite {
        locations,
        output,
        changed,
    })
}

fn read(data: &DataDir, path: &Path) -> Result<Option<Locations>, LocationsError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(LocationsError::Read {
                path: path.to_owned(),
                source,
            });
        }
    };
    let parse_error = |source| LocationsError::Parse {
        path: path.to_owned(),
        source,
    };
    let raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(parse_error)?;
    let schema: crate::document::Schema =
        serde_json::from_value(raw.clone()).map_err(parse_error)?;
    if schema.schema_version != SCHEMA_VERSION {
        return Err(LocationsError::RefusedSchema {
            path: path.to_owned(),
            found: schema.schema_version,
        });
    }
    let has_workspace = raw.get("workspace").is_some();
    let document: LocationsDocument = serde_json::from_value(raw).map_err(parse_error)?;
    validate(data, path, has_workspace, &document.locations)?;
    Ok(Some(document.locations))
}

fn validate(
    data: &DataDir,
    path: &Path,
    has_workspace: bool,
    locations: &Locations,
) -> Result<(), LocationsError> {
    if (has_workspace || locations.pending.is_some()) && data.mode() != RunMode::Installed {
        return Err(LocationsError::FixedWorkspace {
            path: path.to_owned(),
        });
    }
    if !locations.absolute_paths() {
        return Err(LocationsError::RelativePath {
            path: path.to_owned(),
        });
    }
    if let Some(pending) = locations.pending_workspace()
        && !pending.is_valid(locations.workspace(), data.path(DataPath::DefaultWorkspace))
    {
        return Err(LocationsError::InvalidPending {
            path: path.to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/state/src/locations.rs"]
mod tests;
