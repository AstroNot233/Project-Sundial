// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! MultiMC export payload directories and `instance.cfg` display name parsing.

use std::collections::BTreeMap;

use crate::PackError;
use crate::archive::{self, Archive, Entry};

pub(super) fn game_files(
    archive: &Archive,
    root: &str,
) -> Result<BTreeMap<String, Entry>, PackError> {
    for directory in [".minecraft", "minecraft"] {
        let path = format!("{root}{directory}");
        if let Some(files) = read_game_directory(archive, &path)? {
            return Ok(files);
        }
    }
    Ok(BTreeMap::new())
}

fn read_game_directory(
    archive: &Archive,
    path: &str,
) -> Result<Option<BTreeMap<String, Entry>>, PackError> {
    let prefix = format!("{path}/");
    if archive.entry(path).is_some()
        || archive
            .entry(&prefix)
            .is_some_and(|entry| !entry.is_directory())
    {
        return Err(PackError::Invalid(format!("{path} must be a directory")));
    }
    let files = archive::read_layer(archive, &prefix)?;
    let exists = !files.is_empty() || archive.entries_under(&prefix).next().is_some();
    Ok(exists.then_some(files))
}

pub(super) fn read_instance_name(
    archive: &mut Archive,
    root: &str,
    wrapper: &str,
    config_file: &str,
) -> Result<String, PackError> {
    let path = format!("{root}{config_file}");
    let entry = archive.entry(&path).ok_or(PackError::UnknownFormat)?;
    let bytes = archive.manifest(entry, &path)?;
    let config = std::str::from_utf8(&bytes)
        .map_err(|_| PackError::Invalid(format!("{path} is not UTF-8")))?;
    let name = config
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(key, _)| key.trim() == "name")
        .map(|(_, value)| display_name(value))
        .next_back();
    let fallback = if wrapper.is_empty() {
        "MultiMC instance"
    } else {
        wrapper
    };
    Ok(name
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| fallback.to_owned()))
}

fn display_name(value: &str) -> String {
    let mut name = String::new();
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        let next = match character {
            '#' => break,
            '\\' => chars.next().map(|escaped| match escaped {
                'n' | 't' => ' ',
                character => character,
            }),
            character => Some(character),
        };
        name.extend(next.map(|character| match character {
            control if control.is_control() => ' ',
            visible => visible,
        }));
    }
    name.trim().to_owned()
}
