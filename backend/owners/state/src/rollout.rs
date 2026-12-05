// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! L1 rollout and release-channel state.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_storage::{Document, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The rollout document schema this build writes.
pub const ROLLOUT_SCHEMA_VERSION: u32 = 1;

/// A/B assignment for this device user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExperimentBucket {
    #[default]
    A,
    B,
}

/// The A/B assignment and its optional server-provided variant.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentAssignment {
    #[serde(default)]
    pub bucket: ExperimentBucket,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

/// Cloud-controlled switches, kept independent of launcher settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudControl {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub flags: Map<String, Value>,
}

/// The active blue/green release channel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseSlot {
    #[default]
    Blue,
    Green,
}

/// A release channel and the slot that currently serves it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseChannel {
    #[serde(default)]
    pub active: ReleaseSlot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blue_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub green_version: Option<String>,
}

/// The L1 rollout document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rollout {
    #[serde(default)]
    pub experiment: ExperimentAssignment,
    #[serde(default)]
    pub cloud_control: CloudControl,
    #[serde(default)]
    pub release: ReleaseChannel,
    #[serde(flatten, default)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Serialize, Deserialize)]
struct RolloutDocument {
    schema_version: u32,
    #[serde(flatten)]
    rollout: Rollout,
}

#[derive(Debug, thiserror::Error)]
pub enum RolloutError {
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot parse {path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("{path} uses rollout schema {found}; this build writes {ROLLOUT_SCHEMA_VERSION}")]
    RefusedSchema { path: PathBuf, found: u32 },
}

/// Reads the rollout document, returning defaults when it does not exist.
pub fn load(device_root: &Path) -> Result<Rollout, RolloutError> {
    let path = Document::Rollout.path(device_root);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Rollout::default()),
        Err(source) => return Err(RolloutError::Read { path, source }),
    };
    let document: RolloutDocument =
        serde_json::from_slice(&bytes).map_err(|source| RolloutError::Parse {
            path: path.clone(),
            source,
        })?;
    if document.schema_version != ROLLOUT_SCHEMA_VERSION {
        return Err(RolloutError::RefusedSchema {
            path,
            found: document.schema_version,
        });
    }
    Ok(document.rollout)
}

/// A writer-locked edit of the rollout document.
pub fn update<T>(
    device_root: &Path,
    edit: impl FnOnce(&mut Rollout) -> T,
) -> Result<T, RolloutError> {
    let path = Document::Rollout.path(device_root);
    let _lock = Document::Rollout
        .lock(device_root)
        .map_err(|error| RolloutError::Write {
            path: path.clone(),
            source: error.into(),
        })?;
    let mut rollout = load(device_root)?;
    let output = edit(&mut rollout);
    let document = RolloutDocument {
        schema_version: ROLLOUT_SCHEMA_VERSION,
        rollout,
    };
    let bytes = serde_json::to_vec_pretty(&document).map_err(|source| RolloutError::Write {
        path: path.clone(),
        source: io::Error::other(source),
    })?;
    write_atomic(&path, &bytes).map_err(|source| RolloutError::Write { path, source })?;
    Ok(output)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/state/src/rollout.rs"]
mod tests;
