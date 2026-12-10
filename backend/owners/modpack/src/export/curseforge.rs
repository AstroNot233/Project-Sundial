// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The CurseForge pack manifest and its override tree.

use std::collections::BTreeSet;

use serde::Serialize;

use super::{
    BundledFile, CURSEFORGE_MANIFEST, ExportError, ExportPack, OVERRIDES, PackLayout,
    check_pack_tree, loader, overrides_path, validate_metadata,
};

const MANIFEST_TYPE: &str = "minecraftModpack";
const MANIFEST_VERSION: u64 = 1;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest<'a> {
    manifest_type: &'a str,
    manifest_version: u64,
    name: &'a str,
    version: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<&'a str>,
    files: Vec<Entry>,
    overrides: &'a str,
    minecraft: Minecraft<'a>,
}

#[derive(Serialize)]
struct Entry {
    #[serde(rename = "projectID")]
    project: u32,
    #[serde(rename = "fileID")]
    file: u32,
    required: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Minecraft<'a> {
    version: &'a str,
    mod_loaders: Vec<Loader<'a>>,
}

#[derive(Serialize)]
struct Loader<'a> {
    id: &'a str,
    primary: bool,
}

pub(super) fn layout(pack: &ExportPack) -> Result<PackLayout, ExportError> {
    validate_metadata(&pack.metadata)?;
    if pack.files.is_empty() {
        return Err(ExportError::NoFiles);
    }
    let (entries, bundled) = collect(pack);
    check_pack_tree(bundled.iter().map(|file| file.game_path.as_str()))?;
    let loader = loader::curseforge_loader(
        &pack.minecraft,
        pack.loader
            .as_ref()
            .map(|(kind, version)| (kind, version.as_str())),
    )?;
    let primary = loader;
    let manifest = Manifest {
        manifest_type: MANIFEST_TYPE,
        manifest_version: MANIFEST_VERSION,
        name: &pack.metadata.name,
        version: &pack.metadata.version,
        author: pack.metadata.author.as_deref(),
        files: entries,
        overrides: OVERRIDES,
        minecraft: Minecraft {
            version: &pack.minecraft,
            mod_loaders: primary
                .iter()
                .map(|id| Loader { id, primary: true })
                .collect(),
        },
    };
    let listed = manifest.files.len();
    Ok(PackLayout {
        manifest_name: CURSEFORGE_MANIFEST,
        manifest: serde_json::to_vec_pretty(&manifest)?,
        bundled,
        listed,
    })
}

/// Splits the pack into listed CurseForge entries and bundled files.
fn collect(pack: &ExportPack) -> (Vec<Entry>, Vec<BundledFile>) {
    let mut entries = Vec::new();
    let mut bundled = Vec::new();
    let mut listed_ids = BTreeSet::new();
    for file in &pack.files {
        let listed = file
            .listed
            .as_ref()
            .and_then(|listed| listed.curseforge)
            .filter(|ids| {
                representable(file.path.as_str()) && listed_ids.insert((ids.project, ids.file))
            });
        match listed {
            Some(ids) => entries.push(Entry {
                project: ids.project,
                file: ids.file,
                required: !file.disabled,
            }),
            None => {
                let disk_name = file.disk_name();
                bundled.push(BundledFile {
                    archive_path: overrides_path(&disk_name),
                    source_path: disk_name.clone(),
                    game_path: disk_name,
                    size: file.size,
                });
            }
        }
    }
    (entries, bundled)
}

/// CurseForge derives the path from the project class and file name, so only a
/// file that already sits in its content folder can be listed.
fn representable(path: &str) -> bool {
    const FOLDERS: [&str; 4] = ["mods", "resourcepacks", "shaderpacks", "datapacks"];
    let mut segments = path.split('/');
    let folder = segments.next().unwrap_or_default();
    let named = segments.next().is_some_and(|name| !name.is_empty());
    named && segments.next().is_none() && FOLDERS.contains(&folder)
}
