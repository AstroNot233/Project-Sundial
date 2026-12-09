// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::Loader;
use serde::Deserialize;
use std::io::{self, Read, Seek};

const MAX_DESCRIPTOR: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModManifest {
    pub loader: Loader,
    pub id: String,
    pub version: Option<String>,
    pub name: Option<String>,
    pub mixin_configs: Vec<String>,
}

/// Bounded descriptors from one untrusted mod archive.
pub fn read_manifest(jar: impl Read + Seek) -> io::Result<Vec<ModManifest>> {
    let mut archive = zip::ZipArchive::new(jar).map_err(io::Error::other)?;
    let mut manifests = Vec::new();
    for (file, loader) in [
        ("fabric.mod.json", Loader::Fabric),
        ("quilt.mod.json", Loader::Quilt),
        ("META-INF/mods.toml", Loader::Forge),
        ("META-INF/neoforge.mods.toml", Loader::NeoForge),
    ] {
        let Some(text) = entry(&mut archive, file)? else {
            continue;
        };
        let mut parsed = match loader {
            Loader::Fabric | Loader::Quilt => json_manifest(&text, loader)?,
            Loader::Forge | Loader::NeoForge => toml_manifests(&text, loader)?,
        };
        manifests.append(&mut parsed);
    }
    if let Some(text) = entry(&mut archive, "META-INF/MANIFEST.MF")? {
        let mixins = manifest_mixins(&text);
        for manifest in &mut manifests {
            manifest.mixin_configs.extend(mixins.iter().cloned());
            manifest.mixin_configs.sort();
            manifest.mixin_configs.dedup();
        }
    }
    Ok(manifests)
}

fn entry<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
) -> io::Result<Option<String>> {
    let file = match archive.by_name(name) {
        Ok(file) => file,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(io::Error::other(error)),
    };
    if file.size() > MAX_DESCRIPTOR {
        return Ok(None);
    }
    let mut text = String::new();
    file.take(MAX_DESCRIPTOR + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_DESCRIPTOR {
        return Ok(None);
    }
    Ok(Some(text))
}

fn json_manifest(text: &str, loader: Loader) -> io::Result<Vec<ModManifest>> {
    let document: serde_json::Value = serde_json::from_str(text).map_err(io::Error::other)?;
    let metadata = document.get("quilt_loader").unwrap_or(&document);
    let id = metadata
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| io::Error::other("mod descriptor has no ID"))?;
    let name = metadata.get("name").or_else(|| {
        metadata
            .get("metadata")
            .and_then(|metadata| metadata.get("name"))
    });
    let mixins = document.get("mixins").or_else(|| document.get("mixin"));
    Ok(vec![ModManifest {
        loader,
        id: id.to_owned(),
        version: string(metadata.get("version")),
        name: string(name),
        mixin_configs: mixins.map(mixin_configs).unwrap_or_default(),
    }])
}

fn string(value: Option<&serde_json::Value>) -> Option<String> {
    value.and_then(serde_json::Value::as_str).map(str::to_owned)
}

fn mixin_configs(value: &serde_json::Value) -> Vec<String> {
    match value {
        serde_json::Value::String(value) => vec![value.clone()],
        serde_json::Value::Array(values) => values.iter().flat_map(mixin_configs).collect(),
        serde_json::Value::Object(value) => string(value.get("config")).into_iter().collect(),
        _ => Vec::new(),
    }
}

#[derive(Deserialize)]
struct TomlManifest {
    #[serde(default)]
    mods: Vec<TomlMod>,
}
#[derive(Deserialize)]
struct TomlMod {
    #[serde(rename = "modId")]
    id: String,
    version: Option<String>,
    #[serde(rename = "displayName")]
    name: Option<String>,
}

fn toml_manifests(text: &str, loader: Loader) -> io::Result<Vec<ModManifest>> {
    let document: TomlManifest = toml::from_str(text).map_err(io::Error::other)?;
    Ok(document
        .mods
        .into_iter()
        .map(|metadata| ModManifest {
            loader,
            id: metadata.id,
            version: metadata.version,
            name: metadata.name,
            mixin_configs: Vec::new(),
        })
        .collect())
}

fn manifest_mixins(text: &str) -> Vec<String> {
    let mut unfolded = String::new();
    for line in text.lines() {
        if let Some(continuation) = line.strip_prefix(' ') {
            unfolded.push_str(continuation);
        } else {
            unfolded.push('\n');
            unfolded.push_str(line);
        }
    }
    unfolded
        .lines()
        .filter_map(|line| line.strip_prefix("MixinConfigs:"))
        .flat_map(|configs| configs.split(','))
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .collect()
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/mod_metadata/src/manifest.rs"]
mod tests;
