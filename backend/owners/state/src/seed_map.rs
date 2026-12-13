// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Seed map history: recently viewed seeds with their custom markers and progress.

use std::fs;
use std::io;
use std::path::PathBuf;

use axlauncher_storage::{DataDir, Document, write_atomic};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const SCHEMA_VERSION: u32 = 1;
/// The history keeps this many seeds; the oldest entry leaves first.
pub const HISTORY_LIMIT: usize = 30;

/// How a seed entered the history.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeedSource {
    #[default]
    Manual,
    Random,
    World,
}

/// A user-placed map marker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedMarker {
    pub name: String,
    /// Packed `0xRRGGBB`.
    pub color: u32,
    /// Java dimension ID: 0 Overworld, -1 Nether, 1 End.
    pub dimension: i8,
    pub x: i32,
    pub z: i32,
}

/// A structure or point the user marked as visited, keyed by feature bit and position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Completed {
    pub feature: u32,
    pub x: i32,
    pub z: i32,
}

/// A seed the user viewed, newest first in [`SeedHistory::entries`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedEntry {
    pub seed: String,
    pub version: String,
    #[serde(default)]
    pub source: SeedSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default)]
    pub markers: Vec<SavedMarker>,
    #[serde(default)]
    pub completed: Vec<Completed>,
    /// Ore candidates marked as mined, as `[kind, x, y, z]`.
    #[serde(default)]
    pub mined: Vec<[i32; 4]>,
}

impl SeedEntry {
    pub fn new(seed: String, version: String, source: SeedSource) -> Self {
        Self {
            seed,
            version,
            source,
            label: None,
            markers: Vec::new(),
            completed: Vec::new(),
            mined: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeedHistory {
    pub entries: Vec<SeedEntry>,
}

impl SeedHistory {
    /// Moves a seed to the front, keeping its markers and progress when already present.
    pub fn visit(&mut self, mut entry: SeedEntry) {
        if let Some(index) = self.entries.iter().position(|old| old.seed == entry.seed) {
            let old = self.entries.remove(index);
            entry.markers = old.markers;
            entry.completed = old.completed;
            entry.mined = old.mined;
            entry.label = entry.label.or(old.label);
        }
        self.entries.insert(0, entry);
        self.entries.truncate(HISTORY_LIMIT);
    }

    pub fn entry_mut(&mut self, seed: &str) -> Option<&mut SeedEntry> {
        self.entries.iter_mut().find(|entry| entry.seed == seed)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct HistoryDocument {
    schema_version: u32,
    #[serde(flatten)]
    history: SeedHistory,
}

#[derive(Debug, Error)]
pub enum SeedHistoryError {
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot parse {path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("{path} uses unsupported seed map schema {found}")]
    RefusedSchema { path: PathBuf, found: u32 },
}

/// Reads the seed history; a missing document is an empty history.
pub fn load(data: &DataDir) -> Result<SeedHistory, SeedHistoryError> {
    let path = data.document(Document::SeedMap);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(SeedHistory::default()),
        Err(source) => return Err(SeedHistoryError::Read { path, source }),
    };
    let document: HistoryDocument =
        serde_json::from_slice(&bytes).map_err(|source| SeedHistoryError::Parse {
            path: path.clone(),
            source,
        })?;
    if document.schema_version != SCHEMA_VERSION {
        return Err(SeedHistoryError::RefusedSchema {
            path,
            found: document.schema_version,
        });
    }
    Ok(document.history)
}

/// Edits the latest history under the document lock and publishes it atomically.
pub fn update<T>(
    data: &DataDir,
    edit: impl FnOnce(&mut SeedHistory) -> T,
) -> Result<(T, SeedHistory), SeedHistoryError> {
    let path = data.document(Document::SeedMap);
    let failure = |source| SeedHistoryError::Write {
        path: path.clone(),
        source,
    };
    let _lock = data
        .lock_document(Document::SeedMap)
        .map_err(|error| failure(error.into()))?;
    let mut history = load(data)?;
    let result = edit(&mut history);
    let document = HistoryDocument {
        schema_version: SCHEMA_VERSION,
        history,
    };
    let bytes =
        serde_json::to_vec_pretty(&document).map_err(|error| failure(io::Error::other(error)))?;
    write_atomic(&path, &bytes).map_err(failure)?;
    Ok((result, document.history))
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/state/src/seed_map.rs"]
mod tests;
