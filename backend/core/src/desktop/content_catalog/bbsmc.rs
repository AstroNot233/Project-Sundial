// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_catalog::bbsmc::{Catalog, ModpackVersion};
use axlauncher_spi::modrinth::ProjectKey;
use url::Url;

use super::{
    Cursor, Description, DescriptionFormat, Lookup, PAGE_SIZE, Page, PageCursor, ProjectDetails,
    ProjectKind, Query, SearchSort, VersionSummary, modrinth,
};

pub(super) async fn query(query: Query) -> Result<Lookup, String> {
    let catalog = Catalog::public()?;
    match query {
        Query::Search {
            term,
            kind,
            sort,
            cursor,
            target: None,
        } if modpack_kind(kind) => search(&catalog, term, sort, offset(cursor)?).await,
        Query::Project { key, kind } if modpack_kind(kind) => project(&catalog, key)
            .await
            .map(|item| Lookup::Project(Box::new(item))),
        Query::Versions { project_id, cursor } => {
            let key = project_key(project_id)?;
            let project = catalog.modpack(&key).await?;
            versions(&catalog, &project.id, offset(cursor)?)
                .await
                .map(Lookup::Versions)
        }
        _ => Err("BBSMC only supports browsing modpacks.".into()),
    }
}

fn modpack_kind(kind: Option<ProjectKind>) -> bool {
    kind.is_none_or(|kind| kind == ProjectKind::Modpack)
}

fn offset(cursor: Option<PageCursor>) -> Result<u32, String> {
    match cursor.as_ref().map(PageCursor::provider_cursor) {
        None => Ok(0),
        Some(Cursor::BbsMc(offset)) => Ok(offset),
        Some(_) => Err("The page belongs to a different catalog.".into()),
    }
}

async fn search(
    catalog: &Catalog,
    term: String,
    sort: Option<SearchSort>,
    offset: u32,
) -> Result<Lookup, String> {
    let request = modrinth::search_request(term, None, sort, None, offset)
        .map_err(|_| "Invalid BBSMC search.".to_owned())?;
    let page = catalog.search(request).await?;
    let next = page
        .next_offset()
        .map(|offset| PageCursor::new(Cursor::BbsMc(offset)));
    let items = page
        .into_hits()
        .into_iter()
        .filter(|hit| hit.project_type == "modpack")
        .map(modrinth::project_hit)
        .collect();
    Ok(Lookup::Search {
        page: Page { items, next },
        remote_incomplete: false,
    })
}

async fn project(catalog: &Catalog, key: String) -> Result<ProjectDetails, String> {
    let project = catalog.modpack(&project_key(key)?).await?;
    let base_url = Url::parse("https://bbsmc.net/").ok().and_then(|mut url| {
        url.path_segments_mut()
            .ok()?
            .clear()
            .extend(["modpack", &project.slug]);
        Some(url)
    });
    let description = Ok(Description {
        source: project.body.clone(),
        format: DescriptionFormat::Markdown,
        base_url,
    });
    Ok(ProjectDetails {
        versions: versions(catalog, &project.id, 0).await,
        project: modrinth::project_summary(project),
        description,
    })
}

async fn versions(
    catalog: &Catalog,
    project: &str,
    offset: u32,
) -> Result<Page<VersionSummary>, String> {
    let key = project_key(project.to_owned())?;
    let entries = catalog.versions(&key).await?;
    let mut items = entries
        .into_iter()
        .map(ModpackVersion::into_parts)
        .filter(|(version, _)| version.project_id == project)
        .skip(offset as usize)
        .take(usize::from(PAGE_SIZE) + 1)
        .map(|(version, external_downloads)| VersionSummary {
            id: version.id,
            project_id: version.project_id,
            number: version.version_number,
            date: Some(version.date_published),
            channel: Some(version.version_type.into()),
            game_versions: version.game_versions,
            loaders: version.loaders,
            files: Vec::new(),
            external_downloads,
        })
        .collect::<Vec<_>>();
    let next = if items.len() > usize::from(PAGE_SIZE) {
        items.truncate(usize::from(PAGE_SIZE));
        offset
            .checked_add(u32::from(PAGE_SIZE))
            .map(|offset| PageCursor::new(Cursor::BbsMc(offset)))
    } else {
        None
    };
    Ok(Page { items, next })
}

fn project_key(key: String) -> Result<ProjectKey, String> {
    ProjectKey::new(key).map_err(|_| "Enter a BBSMC modpack ID or slug.".into())
}
