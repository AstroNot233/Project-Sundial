// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_index::{Platform, ProjectRef, VersionRecord, VersionRef};
use axlauncher_spi::{curseforge as cf, modrinth as mr};

use crate::{
    curseforge, modrinth,
    ports::{CurseForgeCatalog, ModrinthCatalog},
};

use super::{DownloadSource, primary_file};

#[derive(Clone)]
pub struct PublishedVersion {
    pub record: VersionRecord,
    pub file_name: String,
    pub download: Option<DownloadSource>,
}

/// One entry per requested version, with provider errors scoped to that platform.
pub async fn published_versions(
    modrinth: Option<&impl ModrinthCatalog>,
    curseforge: &impl CurseForgeCatalog,
    versions: &BTreeSet<VersionRef>,
) -> BTreeMap<VersionRef, Result<PublishedVersion, String>> {
    let (modern, forge) = tokio::join!(
        fetch_modrinth(modrinth, versions),
        fetch_curseforge(curseforge, versions)
    );
    modern.into_iter().chain(forge).collect()
}

type Published = BTreeMap<VersionRef, Result<PublishedVersion, String>>;

async fn fetch_modrinth(
    catalog: Option<&impl ModrinthCatalog>,
    versions: &BTreeSet<VersionRef>,
) -> Published {
    let mut results = missing(versions, Platform::Modrinth);
    let ids: Vec<_> = results
        .keys()
        .filter_map(|key| mr::VersionId::new(key.id()).ok())
        .collect();
    if ids.is_empty() {
        return results;
    }
    let Some(catalog) = catalog else {
        return results;
    };
    let files = match catalog.versions_by_id(&ids).await {
        Ok(files) => files,
        Err(error) => {
            results
                .values_mut()
                .for_each(|result| *result = Err(error.to_string()));
            return results;
        }
    };
    for file in files {
        let reference = VersionRef::new(Platform::Modrinth, &file.id);
        if let Some(result) = results.get_mut(&reference) {
            *result = modrinth_file(file).map_err(|error| error.to_string());
        }
    }
    results
}

async fn fetch_curseforge(
    catalog: &impl CurseForgeCatalog,
    versions: &BTreeSet<VersionRef>,
) -> Published {
    let mut results = missing(versions, Platform::CurseForge);
    let ids: Vec<_> = results
        .keys()
        .filter_map(|key| key.id().parse().ok())
        .collect();
    if ids.is_empty() {
        return results;
    }
    let files = match catalog.files(&ids).await {
        Ok(files) => files,
        Err(error) => {
            results
                .values_mut()
                .for_each(|result| *result = Err(error.to_string()));
            return results;
        }
    };
    for file in files {
        let reference = VersionRef::new(Platform::CurseForge, file.id);
        if let Some(result) = results.get_mut(&reference) {
            *result = curseforge_file(&file).map_err(|error| error.to_string());
        }
    }
    results
}

fn missing(versions: &BTreeSet<VersionRef>, platform: Platform) -> Published {
    versions
        .iter()
        .filter(|version| version.platform() == Some(platform))
        .cloned()
        .map(|version| {
            (
                version,
                Err("provider did not return the requested version".into()),
            )
        })
        .collect()
}

impl PublishedVersion {
    pub fn belongs_to(&self, project: &ProjectRef) -> bool {
        &self.record.project == project
    }

    pub fn origins(&self) -> Option<axlauncher_download_spi::PackOrigins> {
        Some(self.download.as_ref()?.origins)
    }
}

pub(super) fn modrinth_file(file: mr::Version) -> Result<PublishedVersion, mr::CatalogError> {
    let primary = primary_file(&file);
    let download = primary.and_then(DownloadSource::modrinth);
    let file_name = primary.map_or_else(String::new, |file| file.filename.clone());
    Ok(PublishedVersion {
        record: modrinth::version(file)?,
        file_name,
        download,
    })
}

pub(super) fn curseforge_file(file: &cf::File) -> Result<PublishedVersion, cf::CatalogError> {
    let mut record = curseforge::version(file)?;
    record.loaders = crate::targets::loader_tags(&file.game_versions);
    Ok(PublishedVersion {
        record,
        file_name: file.file_name.clone(),
        download: DownloadSource::curseforge(file),
    })
}
