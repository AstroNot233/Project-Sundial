// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Helpers for versioned state documents.

use serde::{Deserialize, Deserializer, de::DeserializeOwned};

#[derive(Deserialize)]
pub(crate) struct Schema {
    pub(crate) schema_version: u32,
}

/// A malformed optional preference falls back without invalidating its document.
pub(crate) fn read_preference<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}
