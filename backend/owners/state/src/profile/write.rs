// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Atomic writing and unknown-field preservation for `.axlprofile` markers.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use axlauncher_attributes::compat;
use axlauncher_storage::{DirectoryDocument, write_atomic};
use serde_json::Value;

use crate::document::Schema;

use super::{Profile, ProfileWriteError, SCHEMA_VERSION, is_link};

/// Writes `profile` as the marker of `directory`.
///
/// A marker this build does not own is refused rather than replaced: another
/// schema's document belongs to that build, and an unreadable file may be the
/// only copy of something a user hand-edited. Keys this build does not know
/// survive a rewrite, because a field added by a newer build within the same
/// schema would otherwise be destroyed by saving over it. The retired
/// top-level `content` key is removed on write.
pub fn save(directory: &Path, profile: &Profile) -> Result<(), ProfileWriteError> {
    profile
        .validate()
        .map_err(|reason| ProfileWriteError::Invalid { reason })?;

    let path = DirectoryDocument::Profile.path(directory);
    let existing = read_existing_marker(&path)?;

    let mut document = serde_json::to_value(profile).map_err(|error| ProfileWriteError::Write {
        path: path.clone(),
        source: io::Error::other(error),
    })?;
    if let Some(previous) = existing {
        merge_profile_fields(previous, &mut document);
    }
    // The merge can add entries that this build's rules reject, and a marker
    // that reads back as invalid would make the instance vanish from discovery.
    // The merged document is therefore held to the same rules as the caller's.
    // It is validated through the typed profile; the bytes written are the
    // merged document, so keys this build does not model are not dropped.
    let merged: Profile =
        serde_json::from_value(document.clone()).map_err(|error| ProfileWriteError::Invalid {
            reason: error.to_string(),
        })?;
    merged
        .validate()
        .map_err(|reason| ProfileWriteError::Invalid { reason })?;
    write_marker(path, document)
}

fn read_existing_marker(path: &Path) -> Result<Option<Value>, ProfileWriteError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.is_file() || is_link(&metadata) {
                return Err(ProfileWriteError::RefusedMarker {
                    path: path.to_path_buf(),
                    reason: "the profile marker must be a regular file".into(),
                });
            }
            let bytes = fs::read(path).map_err(|source| ProfileWriteError::Write {
                path: path.to_path_buf(),
                source,
            })?;
            let schema: Schema = serde_json::from_slice(&bytes).map_err(|error| {
                ProfileWriteError::RefusedMarker {
                    path: path.to_path_buf(),
                    reason: format!("it does not parse: {error}"),
                }
            })?;
            if schema.schema_version != SCHEMA_VERSION {
                return Err(ProfileWriteError::RefusedSchema {
                    path: path.to_path_buf(),
                    found: schema.schema_version,
                });
            }
            Ok(serde_json::from_slice::<Value>(&bytes).ok())
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ProfileWriteError::Write {
            path: path.to_path_buf(),
            source,
        }),
    }
}

pub(super) fn write_marker(path: PathBuf, mut document: Value) -> Result<(), ProfileWriteError> {
    strip_retired_content_key(&mut document);
    let bytes = serde_json::to_vec_pretty(&document).map_err(|error| ProfileWriteError::Write {
        path: path.clone(),
        source: io::Error::other(error),
    })?;
    write_atomic(&path, &bytes).map_err(|source| ProfileWriteError::Write { path, source })
}

#[compat(
    reason = "Strip retired top-level content key when rewriting schema 1 .axlprofile documents",
    remove_when = "profile SCHEMA_VERSION is bumped to 2"
)]
fn strip_retired_content_key(document: &mut Value) {
    if let Some(fields) = document.as_object_mut() {
        fields.remove("content");
    }
}

fn merge_profile_fields(mut previous: Value, document: &mut Value) {
    // Clearing the override restores inheritance.
    if let Some(fields) = previous.as_object_mut() {
        fields.remove("memory");
    }
    merge_unknown(previous, document);
}

/// Preserves unknown object fields while replacing arrays and scalars whole.
fn merge_unknown(previous: Value, written: &mut Value) {
    let (Value::Object(previous), Value::Object(written)) = (previous, written) else {
        return;
    };
    for (key, previous_value) in previous {
        if let Some(written_value) = written.get_mut(&key) {
            merge_unknown(previous_value, written_value);
            continue;
        }
        written.insert(key, previous_value);
    }
}
