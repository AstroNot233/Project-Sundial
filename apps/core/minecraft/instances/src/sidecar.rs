// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::path::Path;
use std::{fs, io};

use axlauncher_domain::memory::MaximumHeap;
use axlauncher_storage::ManagedFile;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const SCHEMA_VERSION: u32 = 1;

/// Axolotl-owned preferences kept beside a native Minecraft version.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    schema_version: u32,
    isolated: bool,
    memory: Option<MaximumHeap>,
    playtime: Playtime,
    source: Option<Source>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            isolated: true,
            memory: None,
            playtime: Playtime::default(),
            source: None,
            extra: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn isolated(&self) -> bool {
        self.isolated
    }

    pub fn memory(&self) -> Option<MaximumHeap> {
        self.memory
    }

    pub fn playtime(&self) -> &Playtime {
        &self.playtime
    }

    pub fn source(&self) -> Option<&Source> {
        self.source.as_ref()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Playtime {
    pub total_seconds: u64,
    pub session_count: u64,
    pub last_played_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Source {
    pub provider: String,
    pub project_id: String,
    pub version_id: String,
    pub file_name: Option<String>,
}

pub(super) fn read(directory: &Path) -> io::Result<Settings> {
    let path = ManagedFile::MinecraftInstanceSettings.path(directory);
    let Some(bytes) = read_sidecar(&path)? else {
        return Ok(Settings::default());
    };
    let error = |reason: &dyn std::fmt::Display| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {reason}", path.display()),
        )
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|cause| error(&cause))?;
    if let Some(schema) = value.get("schema_version")
        && schema.as_u64() != Some(u64::from(SCHEMA_VERSION))
    {
        return Err(error(&format_args!("Unsupported sidecar schema {schema}")));
    }
    serde_json::from_value(value).map_err(|cause| error(&cause))
}

fn read_sidecar(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
        Ok(metadata) if metadata.is_file() => fs::read(path).map(Some),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is not a regular sidecar file.", path.display()),
        )),
    }
}
