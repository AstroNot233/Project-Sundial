// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The pack one export writes from its selected files and their identities.

use std::collections::BTreeMap;

use axlauncher_content_index::Sha1;
use axlauncher_modpack::export::{CurseForgeIds, ExportFile, ExportPack, ModrinthFile};
use axlauncher_spi::LoaderKind;
use axlauncher_storage::DataDir;

use super::identify::{Identity, LocalFile, LocalSources};
use super::scan::Candidate;
use super::{ModpackExportError, ModpackExportFormat, ModpackExportRequest};
use crate::desktop::content::ContentInstance;
use crate::desktop::instance_model::LoaderDescriptor;

/// Each selected file's cached identity, read from the content index.
pub(super) fn identities(
    data: &DataDir,
    content: &ContentInstance,
    files: &[Candidate],
    warnings: &mut Vec<String>,
) -> Vec<Option<Identity>> {
    let local = match LocalSources::read(data, content) {
        Ok(local) => local,
        Err(error) => {
            warnings.push(format!("The content cache could not be read: {error}"));
            return files.iter().map(|_| None).collect();
        }
    };
    let names: Vec<String> = files.iter().map(Candidate::disk_name).collect();
    let local_files: Vec<LocalFile<'_>> = files
        .iter()
        .zip(&names)
        .map(|(file, name)| LocalFile {
            disk_name: name,
            path: Some(&file.path),
            size: file.size,
            modified: file.modified,
        })
        .collect();
    local.identify(&local_files, warnings)
}

pub(super) fn pack(
    request: &ModpackExportRequest,
    files: &[Candidate],
    identities: &[Option<Identity>],
    downloads: &BTreeMap<Sha1, ModrinthFile>,
    warnings: &mut Vec<String>,
) -> Result<ExportPack, ModpackExportError> {
    let game = request
        .instance
        .game()
        .ok_or(ModpackExportError::InstanceChanged)?;
    let minecraft = game
        .base()
        .ok_or(ModpackExportError::InstanceChanged)?
        .to_owned();
    let loader = loader(game.loader())?;
    let mut unlisted = 0;
    let mut export_files = Vec::with_capacity(files.len());
    for (file, identity) in files.iter().zip(identities) {
        let (modrinth, curseforge) = references(request.format, identity.as_ref(), downloads);
        if modrinth.is_none() && curseforge.is_none() {
            unlisted += 1;
        }
        export_files.push(ExportFile {
            path: file.path.clone(),
            disabled: file.disabled,
            size: file.size,
            modrinth,
            curseforge,
        });
    }
    warnings.extend(unlisted_warning(unlisted));
    Ok(ExportPack {
        metadata: request.metadata.clone().into(),
        minecraft,
        loader,
        files: export_files,
    })
}

fn unlisted_warning(unlisted: usize) -> Option<String> {
    (unlisted > 0).then(|| {
        format!("{unlisted} files have no catalog source and were bundled in the override tree")
    })
}

fn references(
    format: ModpackExportFormat,
    identity: Option<&Identity>,
    downloads: &BTreeMap<Sha1, ModrinthFile>,
) -> (Option<ModrinthFile>, Option<CurseForgeIds>) {
    let Some(identity) = identity else {
        return (None, None);
    };
    match format {
        ModpackExportFormat::Modrinth => (downloads.get(&identity.sha1).cloned(), None),
        ModpackExportFormat::CurseForge => (None, identity.curseforge),
    }
}

fn loader(
    loader: Option<&LoaderDescriptor<'_>>,
) -> Result<Option<(LoaderKind, String)>, ModpackExportError> {
    let Some(loader) = loader else {
        return Ok(None);
    };
    let kind = LoaderKind::parse(loader.kind()).ok_or_else(|| {
        ModpackExportError::Preparation(format!("unknown mod loader {:?}", loader.kind()))
    })?;
    let version = loader.build().ok_or_else(|| {
        ModpackExportError::Preparation("the instance records no mod loader version".into())
    })?;
    Ok(Some((kind, version.to_owned())))
}
