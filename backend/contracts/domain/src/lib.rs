// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Domain types shared by every system.

pub mod content;
pub mod maven;
pub mod memory;
pub mod pack;

/// The kind of local Minecraft resource represented by an inventory entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    Mod,
    ResourcePack,
    ShaderPack,
    DataPack,
    Schematic,
    World,
    Screenshot,
}

/// Instance names are visible text, independent of the instance directory.
pub fn is_visible_instance_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.chars().any(char::is_control)
}

/// A portable directory name for a Minecraft version. The official catalog
/// includes IDs with internal spaces, including historical pre-releases.
pub fn is_version_id(id: &str) -> bool {
    is_portable_directory_name(id)
}

/// A single directory name usable on Windows, macOS, and Linux.
pub fn is_portable_directory_name(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
    {
        return false;
    }
    // A device name remains reserved on Windows even with an extension.
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    !is_windows_device(stem)
}

fn is_windows_device(stem: &str) -> bool {
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || is_numbered_device(stem)
}

fn is_numbered_device(stem: &str) -> bool {
    let stem = stem.to_ascii_uppercase();
    stem.strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(suffix.as_bytes(), [b'1'..=b'9']) || matches!(suffix, "¹" | "²" | "³")
        })
}

/// A Minecraft language code in its modern spelling, or an empty preference.
pub fn normalize_game_language(value: &str) -> Option<String> {
    let value = value.trim();
    if !value.is_empty()
        && !value
            .split(['-', '_'])
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
    {
        return None;
    }
    Some(value.replace('-', "_").to_ascii_lowercase())
}

/// A stable identifier for anything the launcher persists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id(u64);

impl Id {
    pub fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/contracts/domain/src/lib.rs"]
mod tests;
