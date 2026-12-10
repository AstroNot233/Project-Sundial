// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Resolving a version that inherits from another.
//!
//! A loader's profile is a partial document: it names its vanilla version in
//! `inheritsFrom` and states only what it changes. The format defines how the
//! two combine, and the rules are not the same for every field:
//!
//! - a scalar the child states replaces the parent's, and one it omits is
//!   inherited;
//! - libraries and arguments are **appended**, child after parent, because the
//!   game is meant to see the loader's jars and flags after the vanilla ones;
//! - `jar` names the jar under `versions/` the game runs from, so a loader
//!   profile points at the vanilla client jar instead of one of its own.
//!
//! Resolving by field name, rather than by merging raw JSON, keeps a field the
//! game adds later visible instead of silently dropped.

use std::collections::HashSet;

use axlauncher_storage::{DiagnosticDirectory, GameDir, GameLayout};
use std::io::{self, Read};

use crate::version::{self, Version};

/// How many links a chain may have before it is treated as a loop.
///
/// A real chain is two links, a nested loader at most three. The limit turns a
/// corrupt document into an error instead of a stack exhausted mid-launch.
const MAX_DEPTH: usize = 8;
const MAX_DIAGNOSTIC_DOCUMENT_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) fn documents(game: &GameDir, id: &str) -> Result<Vec<(String, String)>, ChainError> {
    let directory =
        DiagnosticDirectory::open(game.root()).map_err(|source| ChainError::Document {
            source: version::VersionError::Read {
                path: game.root().to_owned(),
                source,
            },
        })?;
    let mut documents = Vec::new();
    let mut next = Some(id.to_owned());
    let mut visited = HashSet::new();
    while let Some(id) = next {
        if !visited.insert(id.clone()) {
            return Err(ChainError::Cycle { id });
        }
        if visited.len() > MAX_DEPTH {
            return Err(ChainError::TooDeep { id });
        }
        let document = diagnostic_document(game, &directory, &id)
            .map_err(|source| ChainError::Document { source })?;
        next = document
            .get("inheritsFrom")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        documents.push((id, document.to_string()));
    }
    Ok(documents)
}

fn diagnostic_document(
    game: &GameDir,
    directory: &DiagnosticDirectory,
    id: &str,
) -> Result<serde_json::Value, version::VersionError> {
    let path = version::document_path(game, id)?;
    let read = || {
        let relative = path.strip_prefix(game.root()).map_err(io::Error::other)?;
        let file = directory.file(relative)?;
        let mut bytes = Vec::new();
        file.take(MAX_DIAGNOSTIC_DOCUMENT_BYTES + 1)
            .read_to_end(&mut bytes)?;
        (bytes.len() as u64 <= MAX_DIAGNOSTIC_DOCUMENT_BYTES)
            .then_some(bytes)
            .ok_or_else(|| io::Error::other("version document exceeds diagnostic read limit"))
    };
    let bytes = read().map_err(|source| version::VersionError::Read {
        path: path.clone(),
        source,
    })?;
    serde_json::from_slice(&bytes).map_err(|source| version::VersionError::Parse { path, source })
}

/// Why a version could not be resolved against what it inherits from.
#[derive(Debug)]
pub enum ChainError {
    /// A document in the chain could not be read or parsed.
    Document { source: version::VersionError },
    /// A profile names the same parent twice, directly or through another.
    Cycle { id: String },
    /// The chain is longer than [`MAX_DEPTH`].
    TooDeep { id: String },
}

impl std::fmt::Display for ChainError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Document { source } => write!(formatter, "{source}"),
            Self::Cycle { id } => write!(formatter, "{id} inherits from itself"),
            Self::TooDeep { id } => write!(
                formatter,
                "{id} inherits through more than {MAX_DEPTH} documents"
            ),
        }
    }
}

impl std::error::Error for ChainError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Document { source } => Some(source),
            Self::Cycle { .. } | Self::TooDeep { .. } => None,
        }
    }
}

/// The document `child` becomes once `parent` is beneath it.
///
/// The child's `id` is kept: it is the name the caller asked for, and the name
/// the game is told. `inherits_from` is cleared, so a resolved document no
/// longer claims to be a fragment of something else.
pub fn merge(parent: Version, child: Version) -> Version {
    let mut libraries = parent.libraries;
    libraries.extend(child.libraries);

    let arguments = match (parent.arguments, child.arguments) {
        (None, None) => None,
        (Some(only), None) | (None, Some(only)) => Some(only),
        (Some(mut parent), Some(child)) => {
            parent.jvm.extend(child.jvm);
            parent.game.extend(child.game);
            parent.default_user_jvm.extend(child.default_user_jvm);
            Some(parent)
        }
    };

    let mut data = parent.data;
    data.extend(child.data);
    let mut processors = parent.processors;
    processors.extend(child.processors);

    Version {
        id: child.id,
        kind: if child.kind.is_empty() {
            parent.kind
        } else {
            child.kind
        },
        release_time: child.release_time.or(parent.release_time),
        main_class: if child.main_class.is_empty() {
            parent.main_class
        } else {
            child.main_class
        },
        libraries,
        arguments,
        minecraft_arguments: child.minecraft_arguments.or(parent.minecraft_arguments),
        asset_index: child.asset_index.or(parent.asset_index),
        assets: child.assets.or(parent.assets),
        java_version: child.java_version.or(parent.java_version),
        inherits_from: None,
        jar: child.jar.or(parent.jar),
        downloads: child.downloads.or(parent.downloads),
        logging: child.logging.or(parent.logging),
        processors,
        data,
    }
}

/// The document `version` describes once everything it inherits is beneath it.
pub fn resolve(game: &GameDir, version: Version) -> Result<Version, ChainError> {
    let id = version.id.clone();
    resolve_for_folder(game, &id, version).map(|(version, _)| version)
}

/// The resolved profile and, for an inherited version, the final ancestor's ID.
pub fn resolve_for_folder(
    game: &GameDir,
    folder: &str,
    version: Version,
) -> Result<(Version, Option<String>), ChainError> {
    resolve_below(game, folder, version, &mut HashSet::new())
}

/// Reads the version in a game tree and everything it inherits from.
///
/// A loader's profile names its vanilla version in `inheritsFrom` and carries
/// only the fields it changes, so the document on disk is not launchable by
/// itself. [`resolve`] applies the parent first and then the profile's own
/// values, which is the order the game's format defines.
pub fn load_resolved(game: &GameDir, id: &str) -> Result<Version, ChainError> {
    let version = version::load(game, id).map_err(|source| ChainError::Document { source })?;
    resolve_for_folder(game, id, version).map(|(version, _)| version)
}

fn resolve_below(
    game: &GameDir,
    folder: &str,
    mut version: Version,
    visited: &mut HashSet<String>,
) -> Result<(Version, Option<String>), ChainError> {
    let minecraft = matches!(game.layout(), GameLayout::Minecraft { .. });
    let key = if minecraft { folder } else { &version.id };
    if !visited.insert(key.to_owned()) {
        return Err(ChainError::Cycle { id: version.id });
    }
    if visited.len() > MAX_DEPTH {
        return Err(ChainError::TooDeep { id: version.id });
    }

    let inherited = if let Some(parent_id) = version.inherits_from.clone() {
        let parent =
            version::load(game, &parent_id).map_err(|source| ChainError::Document { source })?;
        let (parent, ancestor) = resolve_below(game, &parent_id, parent, visited)?;
        let base = ancestor.unwrap_or_else(|| parent.id.clone());
        version = merge(parent, version);
        Some(base)
    } else {
        None
    };

    // A document that names no jar runs from its own folder. Doing this after
    // the merge is what makes a loader profile run the vanilla jar: its parent
    // resolved to the parent's id, the merge kept it because the profile names
    // no jar of its own, and only a profile nobody inherits from falls back to
    // its own id.
    if version.jar.is_none() {
        version.jar = Some(if minecraft {
            folder.to_owned()
        } else {
            version.id.clone()
        });
    }

    Ok((version, inherited))
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/launch/src/chain.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/backend/owners/launch/src/chain/document_tests.rs"]
mod document_tests;
