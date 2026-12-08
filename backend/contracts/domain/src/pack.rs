// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Catalog links and file ownership shared by modpack readers and instance owners.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::content::{ProjectRef, VersionRef};

/// The catalog release and optional files used to install an instance.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct PackLink {
    pub project: ProjectRef,
    pub version: VersionRef,
    pub version_label: String,
    pub file_name: String,
    pub archive_sha1: String,
    pub options: BTreeSet<String>,
}

impl PackLink {
    pub fn validate(&self) -> Result<(), &'static str> {
        validate_origin(&self.project, &self.version)?;
        if !crate::is_visible_instance_name(&self.version_label) {
            return Err("the pack version label must be visible text");
        }
        if !valid_segment(&self.file_name) {
            return Err("the pack archive must have a portable file name");
        }
        if !valid_sha1(&self.archive_sha1) {
            return Err("the pack archive must have a valid SHA-1");
        }
        Ok(())
    }
}

/// Files recorded at installation, keyed by their enabled paths.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PackLock {
    pub files: BTreeMap<PackPath, LockedFile>,
}

impl PackLock {
    pub fn validate(&self) -> Result<(), &'static str> {
        self.files
            .iter()
            .try_for_each(|(path, file)| file.validate_at(path))
    }
}

/// The installed bytes, provider origin and optional-file choice for one path.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct LockedFile {
    pub sha1: String,
    pub size: u64,
    pub origin: Option<(ProjectRef, VersionRef)>,
    pub option: Option<String>,
    pub preserved: bool,
}

impl LockedFile {
    fn validate_at(&self, path: &PackPath) -> Result<(), &'static str> {
        if path.as_str().ends_with(".disabled") {
            return Err("pack locks must use the enabled file name");
        }
        if !valid_sha1(&self.sha1) {
            return Err("a locked file must have a valid SHA-1");
        }
        if let Some((project, version)) = &self.origin {
            validate_origin(project, version)?;
        }
        Ok(())
    }
}

fn valid_sha1(value: &str) -> bool {
    const SHA1_HEX_LENGTH: usize = 40;
    value.len() == SHA1_HEX_LENGTH && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn validate_origin(project: &ProjectRef, version: &VersionRef) -> Result<(), &'static str> {
    if ProjectRef::parse(project.as_str()).is_none()
        || VersionRef::parse(version.as_str()).is_none()
    {
        return Err("invalid catalog reference");
    }
    if project.platform() != version.platform() {
        return Err("the catalog project and version must use the same provider");
    }
    Ok(())
}

/// A portable pack-relative path outside launcher-managed locations.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct PackPath(String);

impl PackPath {
    pub fn parse(path: &str) -> Result<Self, PackPathError> {
        validate_path(path)?;
        Ok(Self(path.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Player data that a pack upgrade keeps once it exists.
    pub fn is_preserved(&self) -> bool {
        let root = self.0.split('/').next().unwrap_or_default();
        ["saves", "options.txt", "servers.dat"]
            .into_iter()
            .any(|name| root.eq_ignore_ascii_case(name))
    }
}

impl TryFrom<String> for PackPath {
    type Error = PackPathError;

    fn try_from(path: String) -> Result<Self, Self::Error> {
        validate_path(&path)?;
        Ok(Self(path))
    }
}

/// The supplied path could not safely name a file in a pack.
#[derive(Debug, PartialEq, Eq)]
pub struct PackPathError;

impl fmt::Display for PackPathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid pack-relative path")
    }
}

impl std::error::Error for PackPathError {}

fn validate_path(path: &str) -> Result<(), PackPathError> {
    const MAX_PATH_LENGTH: usize = 4096;
    const RESERVED_ROOTS: &[&str] = &[
        ".axlprofile",
        ".axlpack",
        ".axl-pack-backup",
        ".axl-runtime",
        ".axlcache",
        ".axl-staging",
        "AXLauncher",
    ];
    let first = path.split('/').next().unwrap_or_default();
    if path.len() > MAX_PATH_LENGTH
        || RESERVED_ROOTS
            .iter()
            .any(|name| first.eq_ignore_ascii_case(name))
        || !path.split('/').all(valid_segment)
    {
        return Err(PackPathError);
    }
    Ok(())
}

fn valid_segment(segment: &str) -> bool {
    const MAX_SEGMENT_LENGTH: usize = 255;
    if segment.len() > MAX_SEGMENT_LENGTH || !crate::is_portable_directory_name(segment) {
        return false;
    }
    !is_reserved_pack_device(segment)
}

fn is_reserved_pack_device(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or(segment)
        .trim_end()
        .to_ascii_uppercase();
    // Pack paths also reserve port zero and device stems before Unicode whitespace.
    matches!(stem.as_str(), "COM0" | "LPT0") || crate::is_windows_device(&stem)
}

#[cfg(test)]
#[path = "../../../../tests/backend/contracts/domain/src/pack.rs"]
mod tests;
