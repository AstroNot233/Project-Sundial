// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ContentIndex, Freshen, Sha1, UpdateKey};
use axlauncher_domain::content::ProjectRef;

use super::{
    CatalogError, ModrinthCatalog, Representatives, ResolveError, UPDATE_BATCH, project_records,
    updates,
};
use crate::{ProjectReplacement, database};

pub(crate) async fn refresh(
    index: &ContentIndex,
    catalog: &impl ModrinthCatalog,
    mut representatives: Representatives,
    mode: Freshen,
) -> Result<(), ResolveError> {
    if representatives.is_empty() {
        return Ok(());
    }
    let stale = database(index.clone(), move |index| {
        let keys: Vec<_> = representatives.keys().cloned().collect();
        let stale = index.stale_projects(&keys, mode)?;
        representatives.retain(|project, _| stale.contains(project));
        Ok(representatives)
    })
    .await?;
    if stale.is_empty() {
        return Ok(());
    }
    let mut versions = Vec::new();
    let projects = project_records(catalog, stale, &mut versions).await?;
    database(index.clone(), move |index| {
        index.store(&versions, &projects, &[], &[])
    })
    .await?;
    Ok(())
}

pub(crate) async fn fetch_project(
    catalog: &impl ModrinthCatalog,
    project: ProjectRef,
    sha1: Sha1,
    keys: Vec<UpdateKey>,
) -> Result<ProjectReplacement, CatalogError> {
    let mut versions = Vec::new();
    let mut projects = project_records(
        catalog,
        [(project.clone(), sha1.clone())].into(),
        &mut versions,
    )
    .await?;
    let record = projects.pop().ok_or(CatalogError::InvalidResponse)?;
    let mut checks = Vec::new();
    let mut groups = std::collections::BTreeMap::<_, Vec<_>>::new();
    for key in keys {
        if let Some(sha1) = key.installed_sha1 {
            groups
                .entry(key.target)
                .or_default()
                .push((key.project, sha1));
        }
    }
    for (target, entries) in groups {
        append_updates(catalog, &target, &entries, &mut versions, &mut checks).await?;
    }
    Ok((record, versions, checks))
}

async fn append_updates(
    catalog: &impl ModrinthCatalog,
    target: &axlauncher_content_index::Target,
    entries: &[(ProjectRef, Sha1)],
    versions: &mut Vec<axlauncher_content_index::VersionRecord>,
    checks: &mut Vec<axlauncher_content_index::UpdateRecord>,
) -> Result<(), CatalogError> {
    for batch in entries.chunks(UPDATE_BATCH) {
        let (found, rows) =
            updates::fetch_batch(catalog, target, batch)
                .await
                .map_err(|error| match error {
                    super::ResolveError::Remote(error) => error,
                    _ => CatalogError::InvalidResponse,
                })?;
        versions.extend(found);
        checks.extend(rows);
    }
    Ok(())
}
