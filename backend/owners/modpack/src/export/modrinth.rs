// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The Modrinth pack manifest and its override tree.

use std::collections::BTreeMap;

use serde::Serialize;

use super::{
    BundledFile, ExportError, ExportPack, MODRINTH_MANIFEST, PackLayout, check_pack_tree, loader,
    overrides_path, validate_hashes, validate_metadata,
};

const FORMAT_VERSION: u64 = 1;
const GAME: &str = "minecraft";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Index<'a> {
    format_version: u64,
    game: &'a str,
    version_id: &'a str,
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<&'a str>,
    files: Vec<File<'a>>,
    dependencies: BTreeMap<&'a str, String>,
}

#[derive(Serialize)]
struct File<'a> {
    path: String,
    hashes: Hashes<'a>,
    downloads: Vec<&'a str>,
    #[serde(rename = "fileSize")]
    file_size: u64,
}

#[derive(Serialize)]
struct Hashes<'a> {
    sha1: &'a str,
    sha512: &'a str,
}

pub(super) fn layout(pack: &ExportPack) -> Result<PackLayout, ExportError> {
    validate_metadata(&pack.metadata)?;
    if pack.files.is_empty() {
        return Err(ExportError::NoFiles);
    }
    let mut files = Vec::new();
    let mut bundled = Vec::new();
    for file in &pack.files {
        let disk_name = file.disk_name();
        match &file.modrinth {
            Some(listed) => {
                validate_hashes(listed)?;
                files.push(File {
                    path: disk_name,
                    hashes: Hashes {
                        sha1: &listed.sha1,
                        sha512: &listed.sha512,
                    },
                    downloads: listed.downloads.iter().map(url::Url::as_str).collect(),
                    file_size: file.size,
                });
            }
            None => bundled.push(BundledFile {
                archive_path: overrides_path(&disk_name),
                source_path: disk_name.clone(),
                game_path: disk_name,
                size: file.size,
            }),
        }
    }
    check_pack_tree(
        files
            .iter()
            .map(|file| file.path.as_str())
            .chain(bundled.iter().map(|file| file.game_path.as_str())),
    )?;
    let dependencies = loader::modrinth_dependencies(
        &pack.minecraft,
        pack.loader
            .as_ref()
            .map(|(kind, version)| (kind, version.as_str())),
    )?
    .into_iter()
    .collect();
    let index = Index {
        format_version: FORMAT_VERSION,
        game: GAME,
        version_id: &pack.metadata.version,
        name: &pack.metadata.name,
        summary: pack.metadata.summary.as_deref(),
        files,
        dependencies,
    };
    let listed = index.files.len();
    Ok(PackLayout {
        manifest_name: MODRINTH_MANIFEST,
        manifest: serde_json::to_vec_pretty(&index)?,
        bundled,
        listed,
    })
}
