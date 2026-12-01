// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use axlauncher_content_index::{Platform, ProjectRef, Target, VersionRecord};
use axlauncher_spi::{curseforge as cf, modrinth as mr};

use crate::{
    ContentEntry, VersionSummary, curseforge, missing_required, modrinth,
    ports::{CurseForgeCatalog, ModrinthCatalog},
    targets,
};

use super::{DownloadSource, primary_file};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateScope {
    Compatible,
    All,
}

pub struct VersionCandidate {
    pub version: VersionSummary,
    pub compatible: bool,
    pub installed: bool,
    pub file_name: String,
    pub download: Option<DownloadSource>,
    pub missing_required: Vec<ProjectRef>,
}

#[derive(Debug, thiserror::Error)]
pub enum CandidateError {
    #[error("the content has no recognized project")]
    UnknownProject,
    #[error(transparent)]
    Modrinth(#[from] mr::CatalogError),
    #[error(transparent)]
    CurseForge(#[from] cf::CatalogError),
}

/// The available provider versions for one identified content entry.
pub async fn candidates(
    modrinth: Option<&impl ModrinthCatalog>,
    curseforge: &impl CurseForgeCatalog,
    entry: &ContentEntry,
    entries: &[ContentEntry],
    target: Option<&Target>,
    scope: CandidateScope,
) -> Result<Vec<VersionCandidate>, CandidateError> {
    let project = entry
        .catalog_details()
        .project
        .ok_or(CandidateError::UnknownProject)?;
    if scope == CandidateScope::Compatible && target.is_none() {
        return Ok(Vec::new());
    }
    let versions = match project.platform() {
        Some(Platform::Modrinth) => {
            modrinth_versions(
                modrinth.ok_or(CandidateError::UnknownProject)?,
                project,
                target,
                scope,
            )
            .await?
        }
        Some(Platform::CurseForge) => {
            curseforge_versions(curseforge, project, target, scope).await?
        }
        None => return Err(CandidateError::UnknownProject),
    };
    let mut output: Vec<_> = versions
        .into_iter()
        .filter(|version| scope == CandidateScope::All || version.compatible)
        .map(|version| version.describe(entry, entries))
        .collect();
    output.sort_by_key(|candidate| std::cmp::Reverse(candidate.version.published_at));
    Ok(output)
}

struct Published {
    record: VersionRecord,
    compatible: bool,
    name: String,
    download: Option<DownloadSource>,
}

impl Published {
    fn describe(self, entry: &ContentEntry, entries: &[ContentEntry]) -> VersionCandidate {
        let version = VersionSummary::from(&self.record);
        let installed = entry.catalog_details().installed_ref == Some(&version.reference);
        let missing_required = missing_required(entries, &version);
        VersionCandidate {
            version,
            compatible: self.compatible,
            installed,
            file_name: self.name,
            download: self.download,
            missing_required,
        }
    }
}

async fn modrinth_versions(
    catalog: &impl ModrinthCatalog,
    project: &ProjectRef,
    target: Option<&Target>,
    scope: CandidateScope,
) -> Result<Vec<Published>, mr::CatalogError> {
    let key = mr::ProjectKey::new(project.id())?;
    let mut filters = mr::VersionFilters {
        limit: Some(100),
        ..Default::default()
    };
    if let Some(target) = target.filter(|_| scope == CandidateScope::Compatible) {
        filters.game_versions.push(target.minecraft().to_owned());
        filters.loaders = target.loaders().to_vec();
    }
    catalog
        .project_versions(&key, &filters)
        .await?
        .into_iter()
        .filter(|version| version.project_id == project.id())
        .map(|version| {
            let compatible = target.is_some_and(|target| {
                version
                    .game_versions
                    .iter()
                    .any(|game| game == target.minecraft())
                    && version
                        .loaders
                        .iter()
                        .any(|loader| target.loaders().contains(loader))
            });
            let file = primary_file(&version);
            let name = file.map_or_else(String::new, |file| file.filename.clone());
            let download = file.and_then(DownloadSource::modrinth);
            Ok(Published {
                record: modrinth::version(version)?,
                compatible,
                name,
                download,
            })
        })
        .collect()
}

async fn curseforge_versions(
    catalog: &impl CurseForgeCatalog,
    project: &ProjectRef,
    target: Option<&Target>,
    scope: CandidateScope,
) -> Result<Vec<Published>, cf::CatalogError> {
    let id: u32 = project
        .id()
        .parse()
        .map_err(|_| cf::CatalogError::InvalidRequest)?;
    let loaders = target.map_or_else(Vec::new, targets::curseforge);
    let mut loaders: Vec<_> = loaders.into_iter().map(Some).collect();
    if loaders.is_empty() && scope == CandidateScope::All {
        loaders.push(None);
    }
    let game = target
        .filter(|_| scope == CandidateScope::Compatible)
        .map(|target| target.minecraft().to_owned());
    let page = cf::PageRequest::new(0, 50)?;
    let mut unique = BTreeMap::new();
    for loader in loaders {
        let filters = cf::FileFilters {
            loader,
            game_version: game.clone(),
            ..Default::default()
        };
        let files = catalog
            .project_files(id, &filters, page)
            .await?
            .into_items();
        unique.extend(
            files
                .into_iter()
                .filter(|file| file.mod_id == id)
                .map(|file| (file.id, (loader, file))),
        );
    }
    unique
        .into_values()
        .map(|(loader, file)| {
            let compatible = loader.is_some()
                && target.is_some_and(|target| {
                    file.game_versions
                        .iter()
                        .any(|game| game == target.minecraft())
                });
            Ok(Published {
                record: curseforge::version(&file)?,
                compatible,
                name: file.file_name.clone(),
                download: DownloadSource::curseforge(&file),
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/content/instance_content/src/operations/candidates.rs"]
mod tests;
