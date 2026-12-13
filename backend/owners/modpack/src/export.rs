// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Writing a modpack archive from the files of one instance.

use std::io::{self, Read, Seek, Write};

use axlauncher_spi::LoaderKind;
use url::Url;

use crate::paths;

mod archive;
mod curseforge;
mod loader;
mod modrinth;

pub use archive::{ExportProgress, ExportReport};

const MODRINTH_MANIFEST: &str = "modrinth.index.json";
const CURSEFORGE_MANIFEST: &str = "manifest.json";
const OVERRIDES: &str = "overrides";

/// The archive format written for one pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// A `.mrpack` archive. Only files with a Modrinth source are listed.
    Modrinth,
    /// A CurseForge `.zip`. Only files with CurseForge project and file IDs are listed.
    CurseForge,
}

/// The CurseForge project and file IDs a CurseForge pack references.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurseForgeIds {
    pub project: u32,
    pub file: u32,
}

/// A Modrinth download and the digests its manifest entry carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModrinthFile {
    pub sha1: String,
    pub sha512: String,
    pub downloads: Vec<Url>,
}

/// Display metadata the written manifest carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportMetadata {
    pub name: String,
    pub version: String,
    pub summary: Option<String>,
    pub author: Option<String>,
}

/// One instance file, by its enabled path, and the sources a manifest may reference.
///
/// Each format lists a file only through its own reference and bundles the rest.
pub struct ExportFile {
    pub path: axlauncher_domain::pack::PackPath,
    /// The on-disk name carries the disabled suffix.
    pub disabled: bool,
    pub size: u64,
    pub modrinth: Option<ModrinthFile>,
    pub curseforge: Option<CurseForgeIds>,
}

impl ExportFile {
    /// The name this file has in the instance directory.
    pub fn disk_name(&self) -> String {
        if self.disabled {
            format!("{}.disabled", self.path.as_str())
        } else {
            self.path.as_str().to_owned()
        }
    }
}

/// The instance contents to write.
pub struct ExportPack {
    pub metadata: ExportMetadata,
    pub minecraft: String,
    pub loader: Option<(LoaderKind, String)>,
    pub files: Vec<ExportFile>,
}

/// Opens instance files by their on-disk relative name.
pub trait FileSource {
    fn open(&mut self, path: &str) -> io::Result<Box<dyn Read + '_>>;
}

/// Writes one complete archive to a caller-owned sink.
pub fn write<W: Write + Seek>(
    out: &mut W,
    format: ExportFormat,
    pack: &ExportPack,
    source: &mut dyn FileSource,
    cancel: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(ExportProgress),
) -> Result<ExportReport, ExportError> {
    let layout = match format {
        ExportFormat::Modrinth => modrinth::layout(pack)?,
        ExportFormat::CurseForge => curseforge::layout(pack)?,
    };
    archive::write(out, layout, source, cancel, progress)
}

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("This mod loader cannot be written to a modpack: {0}")]
    UnsupportedLoader(String),
    #[error("Invalid pack: {0}")]
    Invalid(String),
    #[error("The pack writes two conflicting destinations: {0:?}")]
    Conflict(String),
    #[error("The pack exceeds the {0} limit")]
    TooLarge(&'static str),
    #[error("The instance has no files to export")]
    NoFiles,
    #[error("The export was cancelled")]
    Cancelled,
    #[error("Could not write the archive: {0}")]
    Io(#[from] io::Error),
    #[error("Could not encode the manifest: {0}")]
    Manifest(#[from] serde_json::Error),
    #[error("Could not write ZIP: {0}")]
    Zip(#[from] zip::result::ZipError),
}

/// The entries and manifest one format selected for the archive.
pub(crate) struct PackLayout {
    pub(crate) manifest_name: &'static str,
    pub(crate) manifest: Vec<u8>,
    pub(crate) bundled: Vec<BundledFile>,
    pub(crate) listed: usize,
}

/// One file stored below the archive's override directory.
pub(crate) struct BundledFile {
    /// The name inside the archive, including the override directory.
    pub(crate) archive_path: String,
    /// The name inside the instance directory.
    pub(crate) source_path: String,
    /// The game-relative name the archive installs.
    pub(crate) game_path: String,
    pub(crate) size: u64,
}

pub(crate) fn overrides_path(game_path: &str) -> String {
    format!("{OVERRIDES}/{game_path}")
}

pub(crate) fn validate_metadata(metadata: &ExportMetadata) -> Result<(), ExportError> {
    validate_text("the pack name", &metadata.name)?;
    validate_text("the pack version", &metadata.version)?;
    if let Some(summary) = &metadata.summary {
        validate_text("the summary", summary)?;
    }
    if let Some(author) = &metadata.author {
        validate_text("the author", author)?;
    }
    Ok(())
}

fn validate_text(label: &str, value: &str) -> Result<(), ExportError> {
    const MAX_TEXT: usize = 512;
    if value.trim().is_empty() || value.len() > MAX_TEXT || value.chars().any(char::is_control) {
        return Err(ExportError::Invalid(format!(
            "{label} must contain visible text"
        )));
    }
    Ok(())
}

pub(crate) fn validate_hashes(listed: &ModrinthFile) -> Result<(), ExportError> {
    let sha1_ok =
        listed.sha1.len() == 40 && listed.sha1.bytes().all(|byte| byte.is_ascii_hexdigit());
    let sha512_ok =
        listed.sha512.len() == 128 && listed.sha512.bytes().all(|byte| byte.is_ascii_hexdigit());
    if listed.downloads.is_empty() || !sha1_ok || !sha512_ok {
        return Err(ExportError::Invalid(
            "a listed file needs both digests and one download source".into(),
        ));
    }
    Ok(())
}

fn check_pack_tree<'a>(paths: impl IntoIterator<Item = &'a str>) -> Result<(), ExportError> {
    paths::check_tree(paths).map_err(|error| ExportError::Conflict(error.to_string()))
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/modpack/src/export.rs"]
mod tests;
