// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use axlauncher_domain::pack::PackPath;
use unicode_normalization::UnicodeNormalization;

use crate::PackError;

pub(crate) fn validate(path: &str) -> Result<(), PackError> {
    PackPath::parse(path)
        .map(drop)
        .map_err(|_| PackError::Invalid(format!("unsafe destination {path:?}")))
}

/// Verifies one file tree on case-insensitive and Unicode-normalizing hosts.
pub(crate) fn check_tree<'a>(paths: impl IntoIterator<Item = &'a str>) -> Result<(), PackError> {
    let mut seen = BTreeMap::new();
    for path in paths {
        register_path(&mut seen, path)?;
    }
    Ok(())
}

fn register_path<'a>(
    seen: &mut BTreeMap<String, (&'a str, bool)>,
    path: &'a str,
) -> Result<(), PackError> {
    let normalized = path_key(path);
    let ends = path.match_indices('/').chain([(path.len(), "")]);
    let normalized_ends = normalized
        .match_indices('/')
        .chain([(normalized.len(), "")]);
    for ((end, _), (key_end, _)) in ends.zip(normalized_ends) {
        let prefix = &path[..end];
        let key = normalized[..key_end].to_owned();
        let is_file = end == path.len();
        let previous = seen.insert(key, (prefix, is_file));
        if previous.is_some_and(|(old, was_file)| old != prefix || was_file || is_file) {
            return Err(PackError::Invalid(format!(
                "conflicting destination {path:?}"
            )));
        }
    }
    Ok(())
}

pub(crate) fn path_key(path: &str) -> String {
    path.to_lowercase().nfc().collect()
}

pub(super) fn validate_version(version: &str) -> Result<(), PackError> {
    if version.is_empty()
        || version.len() > 128
        || version.ends_with('.')
        || !version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_+".contains(&byte))
    {
        return Err(PackError::Invalid(format!(
            "invalid game or loader version {version:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/modpack/src/paths.rs"]
mod tests;
