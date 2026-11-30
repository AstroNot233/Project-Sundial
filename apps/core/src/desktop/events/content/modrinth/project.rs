// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ProjectRef, Sha1, Target};
use axlauncher_worker::modrinth::DesktopModrinth;

use super::{CatalogError, project_records, updates};
use crate::desktop::content::ProjectReplacement;

pub(in crate::desktop::events::content) async fn fetch_project(
    catalog: &DesktopModrinth,
    project: ProjectRef,
    sha1: Sha1,
    targets: Vec<Target>,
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
    for target in &targets {
        let (found, rows) =
            updates::fetch_batch(catalog, target, &[(project.clone(), sha1.clone())])
                .await
                .map_err(|error| match error {
                    super::ResolveError::Remote(error) => error,
                    _ => CatalogError::InvalidResponse,
                })?;
        versions.extend(found);
        checks.extend(rows);
    }
    Ok((record, versions, checks))
}
