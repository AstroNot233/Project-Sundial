// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Workspace selection and native Minecraft root registrations.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_storage::{DataDir, Document, RunMode, write_atomic};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::MinecraftRoot;

const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Locations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<PathBuf>,
    #[serde(default)]
    minecraft_roots: Vec<MinecraftRoot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_root: Option<PathBuf>,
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

    fn absolute_paths(&self) -> bool {
        self.workspace()
            .into_iter()
            .chain(self.last_root.as_deref())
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
    #[error(transparent)]
    InvalidLocation(#[from] io::Error),
}

/// Resolves registrations, creating an empty document on the first read.
pub fn load_locations(data: &DataDir) -> Result<Locations, LocationsError> {
    update_locations(data, |_| Ok(())).map(|write| write.locations)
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
    let previous = read(data.mode(), &path)?;
    let mut locations = previous.clone().unwrap_or_default();
    let output = edit(&mut locations)?;
    validate(
        data.mode(),
        &path,
        locations.workspace.is_some(),
        &locations,
    )?;
    let changed = previous.as_ref() != Some(&locations);
    if changed {
        let document = LocationsDocument {
            schema_version: SCHEMA_VERSION,
            locations: locations.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&document)
            .map_err(|error| write_error(io::Error::other(error)))?;
        write_atomic(&path, &bytes).map_err(write_error)?;
    }
    Ok(LocationsWrite {
        locations,
        output,
        changed,
    })
}

fn read(mode: RunMode, path: &Path) -> Result<Option<Locations>, LocationsError> {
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
    validate(mode, path, has_workspace, &document.locations)?;
    Ok(Some(document.locations))
}

fn validate(
    mode: RunMode,
    path: &Path,
    has_workspace: bool,
    locations: &Locations,
) -> Result<(), LocationsError> {
    if has_workspace && mode != RunMode::Installed {
        return Err(LocationsError::FixedWorkspace {
            path: path.to_owned(),
        });
    }
    if !locations.absolute_paths() {
        return Err(LocationsError::RelativePath {
            path: path.to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/state/src/locations.rs"]
mod tests;
