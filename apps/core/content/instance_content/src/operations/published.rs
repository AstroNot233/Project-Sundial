// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_index::VersionRecord;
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
    lookup_versions(modrinth, curseforge, versions)
        .await
        .into_iter()
        .map(|(reference, result)| (reference, result.map_err(|error| error.to_string())))
        .collect()
}

pub(crate) async fn lookup_versions(
    modrinth: Option<&impl ModrinthCatalog>,
    curseforge: &impl CurseForgeCatalog,
    versions: &BTreeSet<VersionRef>,
) -> VersionLookup {
    let (modern, forge) = tokio::join!(
        fetch_modrinth(modrinth, versions),
        fetch_curseforge(curseforge, versions)
    );
    modern.into_iter().chain(forge).collect()
}

pub(crate) type VersionLookup = BTreeMap<VersionRef, Result<PublishedVersion, VersionLookupError>>;

#[derive(Clone, Debug, thiserror::Error)]
pub(crate) enum VersionLookupError {
    #[error("provider did not return the requested version")]
    Unavailable,
    #[error("{0}")]
    Catalog(String),
}

async fn fetch_modrinth(
    catalog: Option<&impl ModrinthCatalog>,
    versions: &BTreeSet<VersionRef>,
) -> VersionLookup {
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
            let error = if matches!(error, mr::CatalogError::NotFound) {
                VersionLookupError::Unavailable
            } else {
                VersionLookupError::Catalog(error.to_string())
            };
            results
                .values_mut()
                .for_each(|result| *result = Err(error.clone()));
            return results;
        }
    };
    for file in files {
        let reference = VersionRef::new(Platform::Modrinth, &file.id);
        if let Some(result) = results.get_mut(&reference) {
            *result =
                modrinth_file(file).map_err(|error| VersionLookupError::Catalog(error.to_string()));
        }
    }
    results
}

async fn fetch_curseforge(
    catalog: &impl CurseForgeCatalog,
    versions: &BTreeSet<VersionRef>,
) -> VersionLookup {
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
            let error = if matches!(error, cf::CatalogError::NotFound) {
                VersionLookupError::Unavailable
            } else {
                VersionLookupError::Catalog(error.to_string())
            };
            results
                .values_mut()
                .for_each(|result| *result = Err(error.clone()));
            return results;
        }
    };
    for file in files {
        let reference = VersionRef::new(Platform::CurseForge, file.id);
        if let Some(result) = results.get_mut(&reference) {
            *result = curseforge_file(&file)
                .map_err(|error| VersionLookupError::Catalog(error.to_string()));
        }
    }
    results
}

fn missing(versions: &BTreeSet<VersionRef>, platform: Platform) -> VersionLookup {
    versions
        .iter()
        .filter(|version| version.platform() == Some(platform))
        .cloned()
        .map(|version| (version, Err(VersionLookupError::Unavailable)))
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
