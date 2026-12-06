// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The L1 launcher-account directory document.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{CredentialRef, LauncherId};

pub(super) const LAUNCHERS_SCHEMA_VERSION: u32 = 1;

#[derive(Deserialize, Serialize)]
pub(super) struct LaunchersFile {
    pub(super) schema_version: u32,
    #[serde(default)]
    pub(super) launchers: Vec<StoredLauncher>,
    #[serde(default)]
    pub(super) selected_launcher: Option<LauncherId>,
    #[serde(default)]
    pub(super) retired_credentials: Vec<CredentialRef>,
    #[serde(flatten, default)]
    pub(super) extra: Map<String, Value>,
}

impl Default for LaunchersFile {
    fn default() -> Self {
        Self {
            schema_version: LAUNCHERS_SCHEMA_VERSION,
            launchers: Vec::new(),
            selected_launcher: None,
            retired_credentials: Vec::new(),
            extra: Map::new(),
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(super) struct StoredLauncher {
    pub(super) id: LauncherId,
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(flatten, default)]
    pub(super) extra: Map<String, Value>,
}
