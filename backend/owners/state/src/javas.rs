// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Machine-local Java registrations and preferences.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_storage::{DataDir, Document, write_atomic};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

const SCHEMA_VERSION: u32 = 1;

/// The user's preferred installation for a Java major.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PreferredJava {
    major_version: u32,
    path: PathBuf,
}

/// The local catalog entries and selections that persist across scans.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Javas {
    preferred: Vec<PreferredJava>,
    installations: BTreeMap<PathBuf, Option<u32>>,
    profiles: BTreeMap<String, PathBuf>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    minecraft: BTreeMap<Uuid, BTreeMap<String, PathBuf>>,
}

impl Javas {
    /// Rebases registrations and every preference that points to them.
    pub fn relocate_paths(
        &mut self,
        mut relocate: impl FnMut(&Path, Option<u32>) -> Option<PathBuf>,
    ) {
        let mut replacements = BTreeMap::new();
        let installations = std::mem::take(&mut self.installations);
        for (path, major) in installations {
            let selected = relocate(&path, major).unwrap_or_else(|| path.clone());
            replacements.insert(path, selected.clone());
            self.installations.insert(selected, major);
        }
        for preferred in &mut self.preferred {
            rebase_preference(
                &mut preferred.path,
                Some(preferred.major_version),
                &replacements,
                &mut relocate,
            );
        }
        rebase_preferences(&mut self.profiles, &replacements, &mut relocate);
        for folders in self.minecraft.values_mut() {
            rebase_preferences(folders, &replacements, &mut relocate);
        }
    }

    pub fn preferred(&self) -> impl Iterator<Item = (u32, &Path)> {
        self.preferred
            .iter()
            .map(|entry| (entry.major_version, entry.path.as_path()))
    }

    /// A major has at most one preferred installation.
    pub fn set_preferred(&mut self, major: u32, path: Option<PathBuf>) {
        self.preferred.retain(|entry| entry.major_version != major);
        if let Some(path) = path {
            self.preferred.push(PreferredJava {
                major_version: major,
                path,
            });
            self.preferred.sort_by_key(|entry| entry.major_version);
        }
    }

    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.installations.keys().map(PathBuf::as_path)
    }

    pub fn installations(&self) -> impl Iterator<Item = (&Path, Option<u32>)> {
        self.installations
            .iter()
            .map(|(path, major)| (path.as_path(), *major))
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.installations.contains_key(path)
    }

    pub fn is_empty(&self) -> bool {
        self.installations.is_empty()
    }

    pub fn add(&mut self, path: PathBuf, major: u32) {
        self.installations.insert(path, Some(major));
    }

    /// Removes a registration and clears preferences that referred to it.
    pub fn remove(&mut self, path: &Path) -> bool {
        if self.installations.remove(path).is_none() {
            return false;
        }
        self.preferred.retain(|entry| entry.path != path);
        self.profiles.retain(|_, selected| selected != path);
        self.minecraft.retain(|_, folders| {
            folders.retain(|_, selected| selected != path);
            !folders.is_empty()
        });
        true
    }

    pub fn profile_preference(&self, id: &str) -> Option<&Path> {
        self.profiles.get(id).map(PathBuf::as_path)
    }

    /// Saves a machine-local override for a portable profile ID.
    pub fn set_profile_preference(&mut self, id: &str, path: Option<PathBuf>) {
        if let Some(path) = path {
            self.profiles.insert(id.to_owned(), path);
        } else {
            self.profiles.remove(id);
        }
    }

    pub fn minecraft_preference(&self, root: Uuid, folder: &str) -> Option<&Path> {
        self.minecraft.get(&root)?.get(folder).map(PathBuf::as_path)
    }

    pub fn set_minecraft_preference(&mut self, root: Uuid, folder: &str, path: Option<PathBuf>) {
        if let Some(path) = path {
            self.minecraft
                .entry(root)
                .or_default()
                .insert(folder.to_owned(), path);
            return;
        }
        let Some(folders) = self.minecraft.get_mut(&root) else {
            return;
        };
        folders.remove(folder);
        if folders.is_empty() {
            self.minecraft.remove(&root);
        }
    }
}

fn rebase_preferences(
    preferences: &mut BTreeMap<String, PathBuf>,
    replacements: &BTreeMap<PathBuf, PathBuf>,
    relocate: &mut impl FnMut(&Path, Option<u32>) -> Option<PathBuf>,
) {
    for path in preferences.values_mut() {
        rebase_preference(path, None, replacements, relocate);
    }
}

fn rebase_preference(
    path: &mut PathBuf,
    major: Option<u32>,
    replacements: &BTreeMap<PathBuf, PathBuf>,
    relocate: &mut impl FnMut(&Path, Option<u32>) -> Option<PathBuf>,
) {
    if let Some(rebased) = replacements
        .get(path)
        .cloned()
        .or_else(|| relocate(path, major))
    {
        *path = rebased;
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct JavasDocument {
    schema_version: u32,
    #[serde(flatten)]
    javas: Javas,
}

#[derive(Debug, Error)]
pub enum JavasError {
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot parse {path}: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write { path: PathBuf, source: io::Error },
    #[error("{path} uses unsupported Java catalog schema {found}")]
    RefusedSchema { path: PathBuf, found: u32 },
}

/// Reads the machine-local preferences for the current data directory.
pub fn load(data: &DataDir) -> Result<Javas, JavasError> {
    let path = data.document(Document::JavaCatalog);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Javas::default()),
        Err(source) => return Err(JavasError::Read { path, source }),
    };
    let document: JavasDocument =
        serde_json::from_slice(&bytes).map_err(|source| JavasError::Parse {
            path: path.clone(),
            source,
        })?;
    if document.schema_version != SCHEMA_VERSION {
        return Err(JavasError::RefusedSchema {
            path,
            found: document.schema_version,
        });
    }
    Ok(document.javas)
}

/// Concurrent writers edit the latest catalog under a lock before atomic publication.
pub fn update<T>(data: &DataDir, edit: impl FnOnce(&mut Javas) -> T) -> Result<T, JavasError> {
    let path = data.document(Document::JavaCatalog);
    let failure = |source| JavasError::Write {
        path: path.clone(),
        source,
    };
    let _lock = data
        .lock_document(Document::JavaCatalog)
        .map_err(|error| failure(error.into()))?;
    let mut javas = load(data)?;
    let result = edit(&mut javas);
    let document = JavasDocument {
        schema_version: SCHEMA_VERSION,
        javas,
    };
    let bytes =
        serde_json::to_vec_pretty(&document).map_err(|error| failure(io::Error::other(error)))?;
    write_atomic(&path, &bytes).map_err(failure)?;
    Ok(result)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/state/src/javas.rs"]
mod tests;
