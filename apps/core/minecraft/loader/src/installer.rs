// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Reading a loader's installer archive.
//!
//! Installation downloads the Forge or NeoForge installer and passes its bytes
//! to the provider. The archive supplies the files for the version profile:
//!
//! - `version.json`: the profile itself, inheriting from the vanilla version;
//! - `install_profile.json`: the processors that patch the client jar, the
//!   tools they run, and the data entries their arguments refer to;
//! - `maven/`: those tools as files, for an installer that expects to find
//!   them beside itself;
//! - `data/`: inputs a data entry names by path inside the jar.
//!
//! Older Forge installers instead carry `versionInfo` and a universal JAR.
//! Modern installers supply an unmodified launch document and a separate
//! recipe. Path-valued recipe entries use the archive files carried with the
//! profile, addressed under the axlauncher.embedded Maven group.

use std::io::{Cursor, Read};
use std::path::Path;

use axlauncher_domain::maven;
use axlauncher_spi::{LoaderError, LoaderFile, LoaderKind, LoaderProfile};
use serde_json::{Map, Value};

#[axlauncher_attributes::compat(
    reason = "Forge installers before 1.12.2 build 2851 embed versionInfo and a universal JAR in install_profile.json instead of a separate version.json and processor recipe",
    remove_when = "Forge v1 inline installer support (pre-1.12.2 build 2851) is dropped"
)]
mod forge_inline;

/// The installation document every modern installer carries.
const INSTALL_PROFILE: &str = "install_profile.json";

/// Where the version profile lives when the installer does not say.
const DEFAULT_PROFILE: &str = "/version.json";

/// The archive folder holding the installer's own Maven artifacts.
const EMBEDDED_MAVEN: &str = "maven/";

/// Where this build places a file it had to lift out of the installer.
const EMBEDDED_GROUP: &str = "axlauncher.embedded";

/// The side this launcher installs.
const CLIENT: &str = "client";
const MAX_INSTALLER_CONTENTS: u64 = 256 * 1024 * 1024;
const MAX_INSTALLER_ENTRY: u64 = 64 * 1024 * 1024;

/// Reads `bytes` as an installer and returns the profile it describes.
pub(crate) fn parse(
    kind: LoaderKind,
    bytes: &[u8],
    game_version: &str,
) -> Result<LoaderProfile, LoaderError> {
    let archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| malformed(kind, format!("the installer is not a zip archive: {error}")))?;
    let mut archive = InstallerArchive {
        zip: archive,
        remaining: MAX_INSTALLER_CONTENTS,
    };

    let mut install: Value = read_json(&mut archive, INSTALL_PROFILE, kind)?;
    if let Some(inline) = try_parse_forge_inline(kind, &mut archive, &install, game_version) {
        return inline;
    }
    let (version_id, document) = read_profile(kind, &mut archive, &install, game_version)?;
    let mut files = resolve_recipe_data(kind, &mut archive, &mut install, &version_id)?;
    files.extend(embedded_maven(kind, &mut archive)?);
    let recipe =
        serde_json::to_vec(&install).map_err(|error| malformed(kind, error.to_string()))?;
    Ok(LoaderProfile {
        version_id,
        document,
        installer_recipe: Some(recipe),
        files,
    })
}

fn read_profile(
    kind: LoaderKind,
    archive: &mut InstallerArchive<'_>,
    install: &Value,
    game_version: &str,
) -> Result<(String, Vec<u8>), LoaderError> {
    let name = install
        .get("json")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_PROFILE)
        .trim_start_matches('/');
    let bytes = read_entry(archive, name, kind)?;
    let document: Value = decode(&bytes, name, kind)?;
    let object = document
        .as_object()
        .ok_or_else(|| malformed(kind, "the installer's version profile is not an object"))?;
    let stated = object
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| legacy_install_version_id(install))
        .ok_or_else(|| malformed(kind, "the installer names no version id"))?;
    let inherits = object
        .get("inheritsFrom")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if inherits != game_version {
        return Err(malformed(
            kind,
            format!("the installer extends {inherits:?}, not Minecraft {game_version}"),
        ));
    }
    Ok((managed_id(kind, stated), bytes))
}

/// The version id this build manages for one installer's stated id.
///
/// NeoForge's 1.20.1 line still ships installers whose profile calls itself
/// `1.20.1-forge-<build>` — the same shape Forge publishes — so the id becomes a
/// directory that an install of the other loader overwrites. Naming the loader
/// keeps the two apart; every other id is kept as stated, so reinstalling a
/// build reaches the same directory.
#[axlauncher_attributes::compat(
    reason = "Forge installers before 1.12.2 build 2851 embed versionInfo and a universal JAR in install_profile.json",
    remove_when = "Forge v1 inline installer support (pre-1.12.2 build 2851) is dropped"
)]
fn try_parse_forge_inline(
    kind: LoaderKind,
    archive: &mut InstallerArchive<'_>,
    install: &Value,
    game_version: &str,
) -> Option<Result<LoaderProfile, LoaderError>> {
    (kind == LoaderKind::Forge && install.get("versionInfo").is_some())
        .then(|| forge_inline::parse(archive, install, game_version))
}

#[axlauncher_attributes::compat(
    reason = "Older Forge installer archives state the profile ID in install_profile.json version when version.json omits id",
    remove_when = "All supported Forge and NeoForge installers state id in version.json"
)]
fn legacy_install_version_id(install: &Value) -> Option<&str> {
    install.get("version").and_then(Value::as_str)
}

#[axlauncher_attributes::compat(
    reason = "NeoForge 1.20.1 installers state version IDs as 1.20.1-forge-<build>, colliding with Forge 1.20.1",
    remove_when = "Minecraft 1.20.1 NeoForge support is dropped"
)]
fn managed_id(kind: LoaderKind, stated: &str) -> String {
    if kind == LoaderKind::NeoForge && stated.contains("-forge-") && !stated.contains("neoforge") {
        return stated.replace("-forge-", "-neoforge-");
    }
    stated.to_string()
}

/// The embedded client inputs travel beside the recipe as Maven files.
fn resolve_recipe_data(
    kind: LoaderKind,
    archive: &mut InstallerArchive<'_>,
    install: &mut Value,
    version_id: &str,
) -> Result<Vec<LoaderFile>, LoaderError> {
    let Some(entries) = install.get_mut("data").and_then(Value::as_object_mut) else {
        return Ok(Vec::new());
    };
    let mut files = Vec::new();
    for (name, value) in entries {
        let mut entry = value.as_object().cloned().unwrap_or_default();
        fold_side(
            kind, archive, &mut entry, name, CLIENT, version_id, &mut files,
        )?;
        *value = Value::Object(entry);
    }
    Ok(files)
}

/// Rewrites one side of a data entry that names a file inside the installer.
fn fold_side(
    kind: LoaderKind,
    archive: &mut InstallerArchive<'_>,
    entry: &mut Map<String, Value>,
    name: &str,
    side: &str,
    version_id: &str,
    files: &mut Vec<LoaderFile>,
) -> Result<(), LoaderError> {
    let Some(value) = entry.get(side).and_then(Value::as_str) else {
        return Ok(());
    };
    let Some(inner) = value.strip_prefix('/') else {
        return Ok(());
    };
    let bytes = read_entry(archive, inner, kind)?;
    let coordinate = embedded_coordinate(version_id, name, side, inner);
    let relative = maven::path(&coordinate)
        .ok_or_else(|| malformed(kind, format!("{coordinate:?} has no Maven path")))?;
    files.push(LoaderFile {
        path: format!("libraries/{}", slash_path(&relative)),
        bytes,
    });
    entry.insert(side.into(), Value::String(format!("[{coordinate}]")));
    Ok(())
}

/// Lifts the installer's own Maven artifacts into the game's library tree.
fn embedded_maven(
    kind: LoaderKind,
    archive: &mut InstallerArchive<'_>,
) -> Result<Vec<LoaderFile>, LoaderError> {
    let names: Vec<String> = archive
        .zip
        .file_names()
        .filter_map(Result::ok)
        .filter(|name| name.starts_with(EMBEDDED_MAVEN) && !name.ends_with('/'))
        .map(|name| name.into_owned())
        .collect();
    let mut files = Vec::with_capacity(names.len());
    for name in names {
        let relative = name.trim_start_matches(EMBEDDED_MAVEN);
        files.push(LoaderFile {
            path: format!("libraries/{relative}"),
            bytes: read_entry(archive, &name, kind)?,
        });
    }
    Ok(files)
}

/// The coordinate a lifted data file is addressed by.
///
/// The version id scopes the artifacts to one installer, and the side keeps a
/// client input and a server input from colliding when a data entry names both.
fn embedded_coordinate(version_id: &str, name: &str, side: &str, inner: &str) -> String {
    let extension = Path::new(inner)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("bin");
    let version = sanitise(version_id);
    let classifier = format!("{}-{side}", sanitise(&name.to_ascii_lowercase()));
    format!("{EMBEDDED_GROUP}:loader:{version}:{classifier}@{extension}")
}

/// Keeps a coordinate component to characters a Maven path can hold.
fn sanitise(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_' | '+') {
                character
            } else {
                '-'
            }
        })
        .collect()
}

/// A path as the document spells it, with `/` between segments.
fn slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn read_json(
    archive: &mut InstallerArchive<'_>,
    name: &str,
    kind: LoaderKind,
) -> Result<Value, LoaderError> {
    let bytes = read_entry(archive, name, kind)?;
    decode(&bytes, name, kind)
}

fn decode(bytes: &[u8], name: &str, kind: LoaderKind) -> Result<Value, LoaderError> {
    serde_json::from_slice(bytes)
        .map_err(|error| malformed(kind, format!("{name} does not parse: {error}")))
}

struct InstallerArchive<'a> {
    zip: zip::ZipArchive<Cursor<&'a [u8]>>,
    remaining: u64,
}

fn read_entry(
    archive: &mut InstallerArchive<'_>,
    name: &str,
    kind: LoaderKind,
) -> Result<Vec<u8>, LoaderError> {
    let entry = archive
        .zip
        .by_name(name)
        .map_err(|_| malformed(kind, format!("the installer has no {name}")))?;
    let size = entry.size();
    archive.remaining = archive
        .remaining
        .checked_sub(size)
        .ok_or_else(|| malformed(kind, "an installer exceeding the unpacked size limit"))?;
    bounded_entry(size, entry)
        .map_err(|error| malformed(kind, format!("{name} cannot be read: {error}")))
}

fn bounded_entry(size: u64, reader: impl Read) -> std::io::Result<Vec<u8>> {
    if size > MAX_INSTALLER_ENTRY {
        return Err(std::io::Error::other(
            "entry exceeds the unpacked size limit",
        ));
    }
    let mut bytes = Vec::new();
    reader.take(size + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err(std::io::Error::other(
            "entry size disagrees with its ZIP directory",
        ));
    }
    Ok(bytes)
}

fn malformed(kind: LoaderKind, reason: impl Into<String>) -> LoaderError {
    LoaderError::Malformed {
        loader: kind,
        reason: reason.into(),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/minecraft/loader/src/installer.rs"]
mod tests;
