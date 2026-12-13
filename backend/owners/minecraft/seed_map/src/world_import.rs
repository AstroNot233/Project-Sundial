// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Reads the seed and game version from a user-selected Java world folder.

use super::VERSIONS;
use axlauncher_storage::ManagedFile;
use flate2::read::{GzDecoder, ZlibDecoder};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    io::{self, Read},
    path::Path,
};

/// What a world folder tells the seed map.
#[derive(Debug, PartialEq, Eq)]
pub struct ImportedWorld {
    pub name: String,
    pub seed: i64,
    /// A version label from [`super::versions`], when the world's version is known.
    pub version: Option<&'static str>,
}

/// Data versions of the releases the seed map lists, newest first.
const DATA_VERSIONS: &[(i32, &str)] = &[
    (5023, "26.3"),
    (4903, "26.2"),
    (4786, "26.1"),
    (4671, "1.21.11"),
    (4554, "1.21.9"),
    (4437, "1.21.6"),
    (4325, "1.21.5"),
    (4189, "1.21.4"),
    (4082, "1.21.3"),
    (3953, "1.21.1"),
    (3463, "1.20.6"),
    (3337, "1.19.4"),
    (3105, "1.19.2"),
    (2860, "1.18.2"),
    (2724, "1.17.1"),
    (2566, "1.16.5"),
    (2225, "1.15.2"),
    (1952, "1.14.4"),
    (1519, "1.13.2"),
    (1139, "1.12.2"),
    (921, "1.11.2"),
    (512, "1.10.2"),
    (169, "1.9.4"),
];

#[derive(Deserialize)]
struct Level {
    #[serde(rename = "Data")]
    data: LevelData,
}

#[derive(Deserialize)]
struct LevelData {
    #[serde(rename = "LevelName")]
    name: Option<String>,
    #[serde(rename = "DataVersion")]
    data_version: Option<i32>,
    #[serde(rename = "Version")]
    version: Option<VersionTag>,
    /// Java 1.16 and later.
    #[serde(rename = "WorldGenSettings")]
    settings: Option<Seeded>,
    /// Java 1.15 and earlier.
    #[serde(rename = "RandomSeed")]
    random_seed: Option<i64>,
}

#[derive(Deserialize)]
struct VersionTag {
    #[serde(rename = "Name")]
    name: Option<String>,
}

#[derive(Deserialize)]
struct Seeded {
    seed: Option<i64>,
}

#[derive(Deserialize)]
struct SplitSettings {
    data: Seeded,
}

fn decompress(raw: &[u8]) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    match raw {
        [0x1f, 0x8b, ..] => GzDecoder::new(raw).read_to_end(&mut bytes)?,
        [0x78, ..] => ZlibDecoder::new(raw).read_to_end(&mut bytes)?,
        _ => return Ok(raw.to_vec()),
    };
    Ok(bytes)
}

fn read_nbt<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let bytes = decompress(&std::fs::read(path)?)?;
    fastnbt::from_bytes(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Recent snapshots move world generation settings into their own file.
fn split_seed(world: &Path) -> io::Result<Option<i64>> {
    match read_nbt::<SplitSettings>(&ManagedFile::WorldGenSettings.path(world)) {
        Ok(settings) => Ok(settings.data.seed),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn version_of(data: &LevelData) -> Option<&'static str> {
    let named = data
        .version
        .as_ref()
        .and_then(|version| version.name.as_deref())
        .and_then(|name| VERSIONS.iter().find(|(label, _)| *label == name.trim()))
        .map(|&(label, _)| label);
    let by_data_version = || {
        let number = data.data_version?;
        DATA_VERSIONS
            .iter()
            .find(|(minimum, _)| number >= *minimum)
            .map(|&(_, label)| label)
    };
    named.or_else(by_data_version)
}

/// Blocking read of `level.dat`; call from a background task.
pub fn read_world(folder: &Path) -> io::Result<ImportedWorld> {
    let Level { data } = read_nbt(&ManagedFile::WorldLevelData.path(folder))?;
    let seed = data
        .settings
        .as_ref()
        .and_then(|settings| settings.seed)
        .or(data.random_seed);
    let seed = match seed {
        Some(seed) => seed,
        None => split_seed(folder)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "The world has no seed"))?,
    };
    let name = data
        .name
        .clone()
        .or_else(|| folder.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    Ok(ImportedWorld {
        name,
        seed,
        version: version_of(&data),
    })
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/minecraft/seed_map/src/world_import.rs"]
mod tests;
