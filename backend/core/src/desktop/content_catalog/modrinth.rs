// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_spi::modrinth::{
    CatalogError, Comparison, Facet, FacetField, HashAlgorithm, HashLookup, ProjectHit, ProjectKey,
    ProjectVersions, Search, SearchResult, SearchSort as ModrinthSort, Version, VersionFilters,
};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;
use url::Url;

use super::{
    Cursor, Description, DescriptionFormat, Lookup, PAGE_SIZE, Page, PageCursor, ProjectDetails,
    ProjectKind, ProjectSummary, Query, SearchSort, VersionFile, VersionSummary,
};

pub(super) async fn query(paths: Option<&DataDir>, query: Query) -> Result<Lookup, String> {
    let paths = paths.ok_or("Set a launcher data directory before querying Modrinth.")?;
    let service = DesktopModrinth::new(paths.clone()).map_err(|error| error.to_string())?;
    let _lease = service.hold();
    match query {
        Query::Search {
            term,
            kind,
            sort,
            cursor,
        } => search(&service, term, kind, sort, offset(cursor)?)
            .await
            .map(Lookup::Search),
        Query::Project { key, .. } => project(&service, key)
            .await
            .map(|item| Lookup::Project(Box::new(item))),
        Query::Versions { project_id, cursor } => versions(&service, project_id, offset(cursor)?)
            .await
            .map(Lookup::Versions),
        Query::Match { value } => match_file(&service, value).await.map(Lookup::Matches),
    }
    .map_err(|error| error.to_string())
}

fn offset(cursor: Option<PageCursor>) -> Result<u32, String> {
    match cursor {
        None => Ok(0),
        Some(PageCursor(Cursor::Modrinth(offset))) => Ok(offset),
        Some(_) => Err("The page belongs to a different catalog.".into()),
    }
}

async fn search(
    service: &DesktopModrinth,
    term: String,
    kind: Option<ProjectKind>,
    sort: Option<SearchSort>,
    offset: u32,
) -> Result<Page<ProjectSummary>, CatalogError> {
    let request = search_request(term, kind, sort, offset)?;
    let SearchResult::Offset(page) = service.search(request).await? else {
        return Err(CatalogError::WorkerProtocol);
    };
    Ok(Page {
        next: page
            .next_offset()
            .map(|offset| PageCursor(Cursor::Modrinth(offset))),
        items: page.into_hits().into_iter().map(project_hit).collect(),
    })
}

fn search_request(
    term: String,
    kind: Option<ProjectKind>,
    sort: Option<SearchSort>,
    offset: u32,
) -> Result<Search, CatalogError> {
    let mut request = Search::new(term, offset, PAGE_SIZE)?;
    if let Some(kind) = kind {
        let project_type = kind.modrinth_type().ok_or(CatalogError::InvalidRequest)?;
        request.facets.push(vec![Facet {
            field: FacetField::ProjectType,
            comparison: Comparison::Equal,
            value: project_type.to_owned(),
        }]);
    }
    let request = match sort {
        Some(SearchSort::Relevance) => request.with_sort(ModrinthSort::Relevance),
        Some(SearchSort::Downloads) => request.with_sort(ModrinthSort::Downloads),
        Some(SearchSort::Featured) => return Err(CatalogError::InvalidRequest),
        None => request,
    };
    Ok(request)
}

fn project_hit(hit: ProjectHit) -> ProjectSummary {
    let kinds = hit_project_types(&hit)
        .iter()
        .filter_map(|value| ProjectKind::from_modrinth(value))
        .collect();
    ProjectSummary {
        id: hit.project_id,
        slug: Some(hit.slug),
        name: hit.title,
        summary: hit.description,
        icon_url: hit.icon_url,
        kinds,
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

async fn project(service: &DesktopModrinth, key: String) -> Result<ProjectDetails, CatalogError> {
    let project_key = ProjectKey::new(key)?;
    let (project, versions) = tokio::join!(
        service.get_project(project_key.clone()),
        list_versions(service, project_key, 0),
    );
    let project = project?;
    let mut base = Url::parse("https://modrinth.com/").expect("fixed project origin");
    base.path_segments_mut()
        .expect("HTTPS project path")
        .pop_if_empty()
        .push(&project.project_type)
        .push(&project.slug);
    Ok(ProjectDetails {
        project: ProjectSummary {
            id: project.id,
            slug: Some(project.slug),
            name: project.title,
            summary: project.description,
            icon_url: project.icon_url,
            kinds: ProjectKind::from_modrinth(&project.project_type)
                .into_iter()
                .collect(),
        },
        description: Ok(Description {
            source: project.body,
            format: DescriptionFormat::Markdown,
            base_url: Some(base),
        }),
        versions: versions.map_err(|error| error.to_string()),
    })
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
        next: next_offset.map(|offset| PageCursor(Cursor::Modrinth(offset))),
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
        game_versions: version.game_versions,
        loaders: version.loaders,
        files: version
            .files
            .into_iter()
            .map(VersionFile::modrinth)
            .collect(),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/content_catalog/modrinth.rs"]
mod tests;
