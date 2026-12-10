// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The loader spellings each manifest requires.

use axlauncher_spi::LoaderKind;

use super::ExportError;
use crate::paths;

/// Modrinth dependency entries, Minecraft first.
pub(super) fn modrinth_dependencies(
    minecraft: &str,
    loader: Option<(&LoaderKind, &str)>,
) -> Result<Vec<(&'static str, String)>, ExportError> {
    validate_version("Minecraft", minecraft)?;
    let mut dependencies = vec![("minecraft", minecraft.to_owned())];
    let Some((kind, version)) = loader else {
        return Ok(dependencies);
    };
    let key = match kind {
        LoaderKind::Fabric => "fabric-loader",
        LoaderKind::Quilt => "quilt-loader",
        LoaderKind::Forge => "forge",
        LoaderKind::NeoForge => "neoforge",
        other => return Err(ExportError::UnsupportedLoader(other.to_string())),
    };
    dependencies.push((key, strip_minecraft_prefix(minecraft, version)?));
    Ok(dependencies)
}

/// The CurseForge loader entry, which names the loader beside its version.
pub(super) fn curseforge_loader(
    minecraft: &str,
    loader: Option<(&LoaderKind, &str)>,
) -> Result<Option<String>, ExportError> {
    validate_version("Minecraft", minecraft)?;
    let Some((kind, version)) = loader else {
        return Ok(None);
    };
    let prefix = match kind {
        LoaderKind::Fabric => "fabric",
        LoaderKind::Quilt => "quilt",
        LoaderKind::Forge => "forge",
        LoaderKind::NeoForge => "neoforge",
        other => return Err(ExportError::UnsupportedLoader(other.to_string())),
    };
    validate_version("the loader", version)?;
    let version = restore_neoforge_prefix(kind, minecraft, version)?;
    Ok(Some(format!("{prefix}-{version}")))
}

/// An instance may have stored the loader version with its game version.
fn strip_minecraft_prefix(minecraft: &str, version: &str) -> Result<String, ExportError> {
    let stripped = version
        .strip_prefix(&format!("{minecraft}-"))
        .unwrap_or(version);
    validate_version("the loader", stripped)?;
    Ok(stripped.to_owned())
}

/// CurseForge names the 1.20.1 NeoForge build by its full installation version.
fn restore_neoforge_prefix(
    kind: &LoaderKind,
    minecraft: &str,
    version: &str,
) -> Result<String, ExportError> {
    let legacy = *kind == LoaderKind::NeoForge && minecraft == "1.20.1";
    if !legacy || version.starts_with("1.20.1-") {
        return Ok(version.to_owned());
    }
    let restored = format!("1.20.1-{version}");
    validate_version("the loader", &restored)?;
    Ok(restored)
}

fn validate_version(label: &str, version: &str) -> Result<(), ExportError> {
    paths::validate_version(version)
        .map_err(|error| ExportError::Invalid(format!("{label} version is invalid: {error}")))
}
