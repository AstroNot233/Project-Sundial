// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef};
use std::collections::BTreeMap;

use axlauncher_content_index::{Channel, Target};
use axlauncher_spi::{curseforge as cf, modrinth as mr};

use crate::{
    VersionSummary,
    listing::VersionSelection,
    ports::{CurseForgeCatalog, ModrinthCatalog},
    targets,
};

use super::{
    DownloadSource, PublishedVersion,
    published::{curseforge_file, modrinth_file},
};

const MODRINTH_PAGE_SIZE: u8 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateScope {
    Compatible,
    All,
}

pub struct VersionQuery {
    pub scope: CandidateScope,
    pub minecraft: Option<String>,
    pub next: Option<VersionCursor>,
}

#[derive(Clone)]
pub struct VersionCursor {
    project: ProjectRef,
    target: Option<Target>,
    scope: CandidateScope,
    minecraft: Option<String>,
    continuation: Continuation,
}

#[derive(Clone)]
enum Continuation {
    Modrinth(u32),
    CurseForge(Vec<(Option<cf::ModLoaderType>, cf::PageRequest)>),
}

impl VersionCursor {
    fn matches(
        &self,
        project: &ProjectRef,
        target: Option<&Target>,
        scope: CandidateScope,
        minecraft: Option<&str>,
    ) -> bool {
        self.project == *project
            && self.target.as_ref() == target
            && self.scope == scope
            && self.minecraft.as_deref() == minecraft
    }
}

pub struct VersionPage {
    pub items: Vec<VersionCandidate>,
    pub next: Option<VersionCursor>,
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
    selection: &VersionSelection,
    target: Option<&Target>,
    query: VersionQuery,
) -> Result<VersionPage, CandidateError> {
    let scope = query.scope;
    let (platform, project) = selection
        .provider_project()
        .ok_or(CandidateError::UnknownProject)?;
    if scope == CandidateScope::Compatible && target.is_none() {
        return Ok(VersionPage {
            items: Vec::new(),
            next: None,
        });
    }
    let (versions, next) = match platform {
        Platform::Modrinth => {
            modrinth_versions(
                modrinth.ok_or(CandidateError::UnknownProject)?,
                project,
                target,
                query,
            )
            .await?
        }
        Platform::CurseForge => curseforge_versions(curseforge, project, target, query).await?,
    };
    let mut output: Vec<_> = versions
        .into_iter()
        .filter(|version| scope == CandidateScope::All || version.compatible)
        .map(|version| version.describe(selection))
        .collect();
    output.sort_by_key(|candidate| std::cmp::Reverse(candidate.version.published_at));
    Ok(VersionPage {
        items: output,
        next,
    })
}

pub(super) struct Published {
    pub(super) version: PublishedVersion,
    pub(super) compatible: bool,
}

impl Published {
    fn describe(self, selection: &VersionSelection) -> VersionCandidate {
        let version = VersionSummary::from(&self.version.record);
        let installed = selection.is_installed(&version.reference);
        let missing_required = selection.missing_required(&version);
        VersionCandidate {
            version,
            compatible: self.compatible,
            installed,
            file_name: self.version.file_name,
            download: self.version.download,
            missing_required,
        }
    }
}

pub(super) type PublishedPage = (Vec<Published>, Option<VersionCursor>);

pub(super) async fn modrinth_versions(
    catalog: &impl ModrinthCatalog,
    project: &ProjectRef,
    target: Option<&Target>,
    query: VersionQuery,
) -> Result<PublishedPage, mr::CatalogError> {
    let key = mr::ProjectKey::new(project.id())?;
    let offset = modrinth_offset(project, target, &query)?;
    let mut filters = mr::VersionFilters {
        limit: Some(MODRINTH_PAGE_SIZE),
        offset: Some(offset),
        ..Default::default()
    };
    if let Some(target) = target.filter(|_| query.scope == CandidateScope::Compatible) {
        filters.game_versions.push(target.minecraft().to_owned());
        filters.loaders = target.loaders().to_vec();
        if target.channel() == Channel::Release {
            filters.version_type = Some(mr::VersionType::Release);
        }
    }
    let page = catalog.project_versions(&key, &filters).await?;
    let next = offset
        .checked_add(u32::from(MODRINTH_PAGE_SIZE))
        .filter(|_| page.len() == usize::from(MODRINTH_PAGE_SIZE))
        .map(|offset| VersionCursor {
            project: project.clone(),
            target: target.cloned(),
            scope: query.scope,
            minecraft: None,
            continuation: Continuation::Modrinth(offset),
        });
    let items = page
        .into_iter()
        .filter(|version| version.project_id == project.id())
        .map(|version| modrinth_version(version, target))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((items, next))
}

fn modrinth_offset(
    project: &ProjectRef,
    target: Option<&Target>,
    query: &VersionQuery,
) -> Result<u32, mr::CatalogError> {
    match &query.next {
        None => Ok(0),
        Some(cursor) => match cursor.continuation {
            Continuation::Modrinth(offset)
                if cursor.matches(project, target, query.scope, None) =>
            {
                Ok(offset)
            }
            _ => Err(mr::CatalogError::InvalidRequest),
        },
    }
}

fn modrinth_version(
    version: mr::Version,
    target: Option<&Target>,
) -> Result<Published, mr::CatalogError> {
    let version = modrinth_file(version)?;
    let compatible = target.is_some_and(|target| {
        version.record.channel <= target.channel()
            && targets::matches_target(&version.record, target, false)
    });
    Ok(Published {
        version,
        compatible,
    })
}

pub(super) async fn curseforge_versions(
    catalog: &impl CurseForgeCatalog,
    project: &ProjectRef,
    target: Option<&Target>,
    query: VersionQuery,
) -> Result<PublishedPage, cf::CatalogError> {
    let id: u32 = project
        .id()
        .parse()
        .map_err(|_| cf::CatalogError::InvalidRequest)?;
    let cursor = curseforge_pages(project, target, query)?;
    let mut unique = BTreeMap::new();
    let mut next = Vec::new();
    let Continuation::CurseForge(pages) = &cursor.continuation else {
        return Err(cf::CatalogError::InvalidRequest);
    };
    for (loader, page) in pages.iter().copied() {
        let filters = cf::FileFilters {
            loader,
            game_version: cursor.minecraft.clone(),
            ..Default::default()
        };
        let files = catalog.project_files(id, &filters, page).await?;
        next.extend(files.next_request().map(|page| (loader, page)));
        let matching = files
            .into_items()
            .into_iter()
            .filter(|file| file.mod_id == id);
        for file in matching {
            merge_version(&mut unique, curseforge_version(loader, file, target)?);
        }
    }
    let versions = unique.into_values().collect();
    let continuation = (!next.is_empty()).then_some(VersionCursor {
        continuation: Continuation::CurseForge(next),
        ..cursor
    });
    Ok((versions, continuation))
}

fn curseforge_pages(
    project: &ProjectRef,
    target: Option<&Target>,
    query: VersionQuery,
) -> Result<VersionCursor, cf::CatalogError> {
    let minecraft = match query.scope {
        CandidateScope::Compatible => target.map(|target| target.minecraft().to_owned()),
        CandidateScope::All => query.minecraft,
    };
    if let Some(cursor) = query.next {
        return cursor
            .matches(project, target, query.scope, minecraft.as_deref())
            .then_some(cursor)
            .ok_or(cf::CatalogError::InvalidRequest);
    }
    let loaders = match query.scope {
        CandidateScope::All => vec![None],
        CandidateScope::Compatible if target.is_some_and(targets::is_pack) => vec![None],
        CandidateScope::Compatible => target
            .into_iter()
            .flat_map(targets::curseforge)
            .map(Some)
            .collect(),
    };
    let page = cf::PageRequest::new(0, 50)?;
    Ok(VersionCursor {
        project: project.clone(),
        target: target.cloned(),
        scope: query.scope,
        minecraft,
        continuation: Continuation::CurseForge(
            loaders.into_iter().map(|loader| (loader, page)).collect(),
        ),
    })
}

fn curseforge_version(
    loader: Option<cf::ModLoaderType>,
    file: cf::File,
    target: Option<&Target>,
) -> Result<Published, cf::CatalogError> {
    let mut version = curseforge_file(&file)?;
    version
        .record
        .loaders
        .extend(loader.map(|loader| targets::loader_name(loader).to_owned()));
    let compatible = target.is_some_and(|target| {
        version.record.channel <= target.channel()
            && targets::matches_target(&version.record, target, loader.is_some())
    });
    Ok(Published {
        version,
        compatible,
    })
}

pub(super) fn merge_version(
    unique: &mut BTreeMap<axlauncher_domain::content::VersionRef, Published>,
    candidate: Published,
) {
    use std::collections::btree_map::Entry;
    match unique.entry(candidate.version.record.reference.clone()) {
        Entry::Vacant(slot) => {
            slot.insert(candidate);
        }
        Entry::Occupied(mut slot) => {
            let version = slot.get_mut();
            version.compatible |= candidate.compatible;
            version
                .version
                .record
                .loaders
                .extend(candidate.version.record.loaders);
            version.version.record.loaders.sort_unstable();
            version.version.record.loaders.dedup();
        }
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/owners/content/instance_content/src/operations/candidates.rs"]
mod tests;
