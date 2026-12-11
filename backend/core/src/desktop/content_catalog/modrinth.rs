// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::desktop::modrinth::DesktopModrinth;
use axlauncher_spi::modrinth::{
    CatalogError, Comparison, Facet, FacetField, HashAlgorithm, HashLookup, Project, ProjectHit,
    ProjectKey, ProjectVersions, Search, SearchResult, SearchSort as ModrinthSort, Version,
    VersionFilters,
};
use axlauncher_storage::DataDir;
use futures::{StreamExt, stream};
use url::Url;

use super::{
    Cursor, Description, DescriptionFormat, Lookup, PAGE_SIZE, Page, PageCursor, ProjectDetails,
    ProjectKind, ProjectSummary, Provider, Query, SearchOrder, SearchTarget, VersionFile,
    VersionSummary, identity::PairMap, lookup_summary, model::SourceWindow,
};

const ALIAS_CHECK_CONCURRENCY: usize = 8;

pub(super) async fn query(
    paths: Option<&DataDir>,
    pairs: &PairMap,
    query: Query,
) -> Result<Lookup, String> {
    paths.ok_or("Set a launcher data directory before querying Modrinth.")?;
    let service = DesktopModrinth;
    match query {
        Query::Search { .. } => return Err("Expected a Modrinth project or file lookup.".into()),
        Query::Project { key, .. } => project(&service, pairs, key)
            .await
            .map(|item| Lookup::Project(Box::new(item))),
        Query::Versions {
            project_id, cursor, ..
        } => versions(&service, project_id, offset(cursor)?)
            .await
            .map(Lookup::Versions),
        Query::Match { value, .. } => match_file(&service, value).await.map(Lookup::Matches),
    }
    .map_err(|error| error.to_string())
}

fn offset(cursor: Option<PageCursor>) -> Result<u32, String> {
    match cursor.as_ref().map(PageCursor::provider_cursor) {
        None => Ok(0),
        Some(Some(Cursor::Modrinth(offset))) => Ok(offset),
        Some(_) => Err("The page belongs to a different catalog.".into()),
    }
}

pub(super) async fn search_window(
    term: String,
    kind: ProjectKind,
    target: Option<&SearchTarget>,
    order: SearchOrder,
    offset: u32,
) -> Result<SourceWindow, CatalogError> {
    let request = search_request(term, kind, order, target, offset)?;
    let SearchResult::Offset(page) = DesktopModrinth.search(request).await? else {
        return Err(CatalogError::InvalidResponse);
    };
    Ok(SourceWindow {
        sha1: Vec::new(),
        next: page.next_offset().map(Cursor::Modrinth),
        items: page
            .into_hits()
            .into_iter()
            .map(|hit| project_hit(hit, Provider::Modrinth))
            .collect(),
    })
}

pub(super) fn search_request(
    term: String,
    kind: ProjectKind,
    order: SearchOrder,
    target: Option<&SearchTarget>,
    offset: u32,
) -> Result<Search, CatalogError> {
    let mut request = Search::new(term, offset, PAGE_SIZE)?;
    let project_type = kind.modrinth_type().ok_or(CatalogError::InvalidRequest)?;
    request
        .facets
        .push(vec![equals(FacetField::ProjectType, project_type)]);
    if let Some(target) = target {
        request
            .facets
            .push(vec![equals(FacetField::Versions, target.minecraft())]);
        request.facets.push(
            target
                .loaders()
                .iter()
                .map(|loader| equals(FacetField::Categories, loader))
                .collect(),
        );
    }
    Ok(request.with_sort(match order {
        SearchOrder::Automatic => ModrinthSort::Relevance,
        SearchOrder::Downloads => ModrinthSort::Downloads,
    }))
}

fn equals(field: FacetField, value: &str) -> Facet {
    Facet {
        field,
        comparison: Comparison::Equal,
        value: value.to_owned(),
    }
}

pub(super) fn project_hit(hit: ProjectHit, source: Provider) -> ProjectSummary {
    let kinds = hit_project_types(&hit)
        .iter()
        .filter_map(|value| ProjectKind::from_modrinth(value))
        .collect();
    ProjectSummary {
        source,
        counterpart: None,
        id: hit.project_id,
        slug: Some(hit.slug),
        name: hit.title,
        summary: hit.description,
        icon_url: hit.icon_url,
        name_zh: None,
        name_en: None,
        downloads: Some(hit.downloads),
        updated: hit.date_modified,
        categories: hit.display_categories,
        kinds,
    }
}

pub(super) async fn local_projects(
    ids: Vec<String>,
    kind: ProjectKind,
    target: Option<&SearchTarget>,
) -> Result<Vec<ProjectSummary>, CatalogError> {
    let keys = ids
        .into_iter()
        .map(ProjectKey::new)
        .collect::<Result<Vec<_>, _>>()?;
    let projects = DesktopModrinth.get_projects_batched(&keys).await?;
    let candidates = projects.into_iter().filter(|project| {
        kind.modrinth_type() == Some(project.project_type.as_str())
            && target.is_none_or(|target| might_match_target(project, target))
    });
    let matched: Vec<_> = stream::iter(candidates)
        .map(|project| async move {
            let Some(target) = target else { return Some(project) };
            match has_matching_version(&DesktopModrinth, &project.id, target).await {
                Ok(true) => Some(project),
                Ok(false) => None,
                Err(error) => {
                    tracing::debug!(%error, project = %project.id, "could not verify local catalog match");
                    None
                }
            }
        })
        .buffered(ALIAS_CHECK_CONCURRENCY)
        .collect()
        .await;
    Ok(matched
        .into_iter()
        .flatten()
        .map(|project| project_summary(project, Provider::Modrinth))
        .collect())
}

fn might_match_target(project: &Project, target: &SearchTarget) -> bool {
    project
        .game_versions
        .iter()
        .any(|version| version == target.minecraft())
        && project
            .loaders
            .iter()
            .any(|loader| target.loaders().contains(loader))
}

async fn has_matching_version(
    service: &DesktopModrinth,
    id: &str,
    target: &SearchTarget,
) -> Result<bool, CatalogError> {
    let versions = service
        .list_versions(ProjectVersions {
            project: ProjectKey::new(id)?,
            filters: VersionFilters {
                game_versions: vec![target.minecraft().to_owned()],
                loaders: target.loaders().to_vec(),
                limit: Some(1),
                ..VersionFilters::default()
            },
        })
        .await?;
    Ok(versions
        .iter()
        .any(|version| version.project_id == id && version_matches_target(version, target)))
}

fn version_matches_target(version: &Version, target: &SearchTarget) -> bool {
    version
        .game_versions
        .iter()
        .any(|game| game == target.minecraft())
        && version
            .loaders
            .iter()
            .any(|loader| target.loaders().contains(loader))
}

pub(super) fn project_summary(project: Project, source: Provider) -> ProjectSummary {
    ProjectSummary {
        source,
        counterpart: None,
        id: project.id,
        slug: Some(project.slug),
        name: project.title,
        summary: project.description,
        icon_url: project.icon_url,
        name_zh: None,
        name_en: None,
        downloads: Some(project.downloads),
        updated: project.updated,
        categories: project.categories,
        kinds: ProjectKind::from_modrinth(&project.project_type)
            .into_iter()
            .collect(),
    }
}

fn hit_project_types(hit: &ProjectHit) -> &[String] {
    if hit.all_project_types.is_empty() {
        return legacy_singular_project_type(hit);
    }
    &hit.all_project_types
}

#[axlauncher_attributes::compat(
    reason = "Fall back to Modrinth v2 singular project_type when all_project_types is empty",
    remove_when = "Desktop Modrinth search uses v3 project_types exclusively"
)]
fn legacy_singular_project_type(hit: &ProjectHit) -> &[String] {
    std::slice::from_ref(&hit.project_type)
}

async fn project(
    service: &DesktopModrinth,
    pairs: &PairMap,
    key: String,
) -> Result<ProjectDetails, CatalogError> {
    let project_key = ProjectKey::new(key)?;
    let metadata = project_details(service, pairs, project_key.clone());
    let ((project, description, counterpart), versions) = tokio::try_join!(metadata, async {
        Ok::<_, CatalogError>(list_versions(service, project_key, 0).await)
    })?;
    Ok(ProjectDetails {
        description: Ok(description),
        project,
        counterpart,
        versions: versions.map_err(|error| error.to_string()),
    })
}

async fn project_details(
    service: &DesktopModrinth,
    pairs: &PairMap,
    key: ProjectKey,
) -> Result<(ProjectSummary, Description, Option<ProjectSummary>), CatalogError> {
    let project = service.get_project(key).await?;
    let mut base = Url::parse("https://modrinth.com/").expect("fixed project origin");
    base.path_segments_mut()
        .expect("HTTPS project path")
        .pop_if_empty()
        .push(&project.project_type)
        .push(&project.slug);
    let description = Description {
        source: project.body.clone(),
        format: DescriptionFormat::Markdown,
        base_url: Some(base),
    };
    let mut project = project_summary(project, Provider::Modrinth);
    project.identify(pairs);
    let counterpart = pairs.details(&project.source_ref(), lookup_summary).await;
    Ok((project, description, counterpart))
}

pub(super) async fn summary(id: &str) -> Result<ProjectSummary, CatalogError> {
    DesktopModrinth
        .get_project(ProjectKey::new(id)?)
        .await
        .map(|project| project_summary(project, Provider::Modrinth))
}

async fn versions(
    service: &DesktopModrinth,
    project: String,
    offset: u32,
) -> Result<Page<VersionSummary>, CatalogError> {
    list_versions(service, ProjectKey::new(project)?, offset).await
}

async fn list_versions(
    service: &DesktopModrinth,
    project: ProjectKey,
    offset: u32,
) -> Result<Page<VersionSummary>, CatalogError> {
    let items = service
        .list_versions(ProjectVersions {
            project,
            filters: VersionFilters {
                limit: Some(PAGE_SIZE + 1),
                offset: Some(offset),
                ..VersionFilters::default()
            },
        })
        .await?;
    let next_offset = (items.len() > usize::from(PAGE_SIZE))
        .then(|| offset.checked_add(u32::from(PAGE_SIZE)))
        .flatten();
    Ok(Page {
        items: items
            .into_iter()
            .take(usize::from(PAGE_SIZE))
            .map(version_summary)
            .collect(),
        next: next_offset.map(|offset| PageCursor::new(Cursor::Modrinth(offset))),
    })
}

async fn match_file(
    service: &DesktopModrinth,
    value: String,
) -> Result<Vec<VersionSummary>, CatalogError> {
    let hash = HashLookup {
        algorithm: HashAlgorithm::Sha1,
        hash: value,
        version: None,
    };
    match service.version_by_hash(hash).await {
        Ok(version) => Ok(vec![version_summary(version)]),
        Err(CatalogError::NotFound) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn version_summary(version: Version) -> VersionSummary {
    VersionSummary {
        id: version.id,
        project_id: version.project_id,
        number: version.version_number,
        date: Some(version.date_published),
        channel: Some(version.version_type.into()),
        game_versions: version.game_versions,
        loaders: version.loaders,
        files: version
            .files
            .into_iter()
            .map(VersionFile::modrinth)
            .collect(),
        external_downloads: Vec::new(),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/content_catalog/modrinth.rs"]
mod tests;
