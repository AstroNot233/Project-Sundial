// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_names::NameIndex;
use axlauncher_spi::curseforge::FileReleaseType;
use url::Url;

use super::super::curseforge::{
    CatalogError, DesktopCurseForge, File, Mod, PageRequest, Search, SearchSort as CurseForgeSort,
    SortOrder,
};
use super::{
    Cursor, Description, DescriptionFormat, Lookup, PAGE_SIZE, Page, PageCursor, ProjectDetails,
    ProjectKind, ProjectSummary, Query, ReleaseChannel, SearchSort, SearchTarget, VersionFile,
    VersionSummary,
};

pub(super) async fn query(names: &NameIndex, query: Query) -> Result<Lookup, String> {
    match query {
        Query::Search {
            term,
            target,
            kind,
            sort,
            cursor,
        } => {
            return super::search::merge(
                names,
                super::Provider::CurseForge,
                term,
                sort,
                cursor,
                |term, cursor| async {
                    search(
                        term,
                        kind,
                        sort,
                        target.as_ref(),
                        page_request(cursor).map_err(|_| CatalogError::InvalidRequest)?,
                    )
                    .await
                },
                |ids| local_projects(ids, kind, target.as_ref()),
            )
            .await;
        }
        Query::Project { key, kind } => project(&key, kind)
            .await
            .map(|item| Lookup::Project(Box::new(item))),
        Query::Versions { project_id, cursor } => {
            versions(parse_id(&project_id)?, page_request(cursor)?)
                .await
                .map(Lookup::Versions)
        }
        Query::Match { value } => match_files(parse_fingerprint(&value)?)
            .await
            .map(Lookup::Matches),
    }
    .map_err(|error| error.to_string())
}

fn page_request(cursor: Option<PageCursor>) -> Result<PageRequest, String> {
    match cursor.as_ref().map(PageCursor::provider_cursor) {
        None => PageRequest::new(0, PAGE_SIZE).map_err(|error| error.to_string()),
        Some(Cursor::CurseForge(page)) => Ok(page),
        Some(_) => Err("The page belongs to a different catalog.".into()),
    }
}

async fn search(
    term: String,
    kind: Option<ProjectKind>,
    sort: Option<SearchSort>,
    target: Option<&SearchTarget>,
    page: PageRequest,
) -> Result<Page<ProjectSummary>, CatalogError> {
    let request = Search::new(term, page)?;
    let request = match kind {
        Some(kind) => request.with_class(kind.curseforge_class())?,
        None => request,
    };
    let request = match target {
        Some(target) => request
            .with_game_version(target.minecraft())?
            .with_loaders(target.curseforge_loaders())?,
        None => request,
    };
    let request = match sort {
        Some(SearchSort::Featured) => {
            request.with_sort(CurseForgeSort::Featured, SortOrder::Descending)
        }
        Some(SearchSort::Downloads) => {
            request.with_sort(CurseForgeSort::TotalDownloads, SortOrder::Descending)
        }
        Some(SearchSort::Relevance) => return Err(CatalogError::InvalidRequest),
        None => request,
    };
    let page = DesktopCurseForge.search(request).await?;
    Ok(Page {
        next: page
            .next_request()
            .map(|page| PageCursor::new(Cursor::CurseForge(page))),
        items: page.into_items().into_iter().map(project_summary).collect(),
    })
}

async fn project(key: &str, kind: Option<ProjectKind>) -> Result<ProjectDetails, CatalogError> {
    let project = match key.parse::<u32>() {
        Ok(id) => DesktopCurseForge.get_mod(id).await?,
        Err(_) => {
            DesktopCurseForge
                .get_mod_by_slug(key, kind.map(ProjectKind::curseforge_class))
                .await?
        }
    };
    let (description, versions) = tokio::join!(
        DesktopCurseForge.description(project.id),
        versions(project.id, PageRequest::new(0, PAGE_SIZE)?)
    );
    let base_url = project
        .links
        .website_url
        .as_deref()
        .and_then(|url| Url::parse(url).ok());
    Ok(ProjectDetails {
        project: project_summary(project),
        description: description
            .map(|source| Description {
                source,
                format: DescriptionFormat::Html,
                base_url,
            })
            .map_err(|error| error.to_string()),
        versions: versions.map_err(|error| error.to_string()),
    })
}

async fn versions(
    project: u32,
    request: PageRequest,
) -> Result<Page<VersionSummary>, CatalogError> {
    let page = DesktopCurseForge.list_files(project, request).await?;
    Ok(Page {
        next: page
            .next_request()
            .map(|page| PageCursor::new(Cursor::CurseForge(page))),
        items: client_versions(page.into_items()),
    })
}

fn client_versions(files: Vec<File>) -> Vec<VersionSummary> {
    files
        .into_iter()
        .filter(|file| file.is_server_pack != Some(true))
        .map(version_summary)
        .collect()
}

async fn match_files(fingerprint: u32) -> Result<Vec<VersionSummary>, CatalogError> {
    let mut matches = DesktopCurseForge.match_fingerprints(&[fingerprint]).await?;
    Ok(matches
        .remove(&fingerprint)
        .unwrap_or_default()
        .into_iter()
        .map(version_summary)
        .collect())
}

fn parse_id(id: &str) -> Result<u32, String> {
    id.parse()
        .map_err(|_| "Enter a CurseForge project ID.".into())
}

fn parse_fingerprint(value: &str) -> Result<u32, String> {
    value
        .parse()
        .map_err(|_| "Enter a numeric CurseForge file fingerprint.".into())
}

fn project_summary(project: Mod) -> ProjectSummary {
    ProjectSummary {
        id: project.id.to_string(),
        slug: Some(project.slug),
        name: project.name,
        summary: project.summary,
        name_zh: None,
        name_en: None,
        downloads: project.download_count,
        updated: project.date_modified,
        categories: project
            .categories
            .into_iter()
            .filter(|category| category.is_class != Some(true))
            .map(|category| category.name)
            .collect(),
        icon_url: project.logo.and_then(|logo| {
            logo.thumbnail_url
                .filter(|url| !url.trim().is_empty())
                .or_else(|| (!logo.url.trim().is_empty()).then_some(logo.url))
        }),
        kinds: project
            .class_id
            .and_then(ProjectKind::from_curseforge)
            .into_iter()
            .collect(),
    }
}

async fn local_projects(
    ids: Vec<String>,
    kind: Option<ProjectKind>,
    target: Option<&SearchTarget>,
) -> Result<Vec<super::search::LocalProject>, CatalogError> {
    let ids = ids
        .into_iter()
        .filter_map(|id| id.parse().ok())
        .collect::<Vec<_>>();
    let projects = DesktopCurseForge.get_mods(&ids).await?;
    Ok(projects
        .into_iter()
        .filter(|project| {
            kind.is_none_or(|kind| project.class_id == Some(kind.curseforge_class()))
                && target.is_none_or(|target| matches_target(project, target))
        })
        .map(|project| super::search::LocalProject {
            downloads: project.download_count.unwrap_or_default(),
            featured: project.is_featured.unwrap_or(false),
            summary: project_summary(project),
        })
        .collect())
}

fn matches_target(project: &Mod, target: &SearchTarget) -> bool {
    let loaders = target.curseforge_loaders();
    project.latest_files_indexes.iter().any(|file| {
        file.game_version == target.minecraft()
            && (loaders.is_empty()
                || loaders
                    .iter()
                    .any(|loader| file.mod_loader == Some(*loader as u8)))
    }) || project.latest_files.iter().any(|file| {
        file.game_versions
            .iter()
            .any(|version| version == target.minecraft())
            && (loaders.is_empty()
                || axlauncher_instance_content::targets::loader_tags(&file.game_versions)
                    .iter()
                    .any(|loader| target.loaders().contains(loader)))
    })
}

fn version_summary(file: File) -> VersionSummary {
    let download = VersionFile::curseforge(&file);
    let loaders = axlauncher_instance_content::targets::loader_tags(&file.game_versions);
    let channel = match file.release_type {
        Some(FileReleaseType::Release) => Some(ReleaseChannel::Release),
        Some(FileReleaseType::Beta) => Some(ReleaseChannel::Beta),
        Some(FileReleaseType::Alpha) => Some(ReleaseChannel::Alpha),
        Some(FileReleaseType::Unknown(_)) | None => None,
    };
    VersionSummary {
        id: file.id.to_string(),
        project_id: file.mod_id.to_string(),
        number: file.display_name,
        date: file.file_date,
        channel,
        game_versions: file.game_versions,
        loaders,
        files: vec![download],
        external_downloads: Vec::new(),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/content_catalog/curseforge.rs"]
mod tests;
