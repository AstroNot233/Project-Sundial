// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io;

use sha2::{Digest, Sha256};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::{DataDir, DataPath};

/// Identifies one game attempt without exposing its launcher data path.
#[derive(Debug, Clone)]
pub struct GameMarker {
    root: String,
    attempt: uuid::Uuid,
}

impl GameMarker {
    pub fn new(data: &DataDir, attempt: uuid::Uuid) -> Self {
        Self {
            root: root_prefix(data),
            attempt,
        }
    }

    /// The opaque property carried by the game JVM command line.
    pub fn jvm_argument(&self) -> String {
        format!("{}{}", self.root, self.attempt.simple())
    }
}

/// Games remain discoverable after their launching desktop session ends.
pub fn workspace_games_running(data: &DataDir) -> io::Result<bool> {
    let prefix = root_prefix(data);
    let mut system = System::new().map_err(io::Error::other)?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    Ok(system.processes().values().any(|process| {
        process
            .cmd()
            .iter()
            .any(|argument| argument.to_string_lossy().starts_with(&prefix))
    }))
}

fn root_prefix(data: &DataDir) -> String {
    let digest = Sha256::digest(data.path(DataPath::Config).as_os_str().as_encoded_bytes());
    let root = digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("-Daxolotl.game={root}.")
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/storage/src/game_marker.rs"]
mod tests;
