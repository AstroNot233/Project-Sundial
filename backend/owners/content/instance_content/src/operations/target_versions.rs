// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef};
use std::collections::BTreeMap;

use axlauncher_content_index::{Channel, Target};
use axlauncher_spi::curseforge as cf;

use crate::ports::{CurseForgeCatalog, ModrinthCatalog};

use super::candidates::{curseforge_versions, merge_version, modrinth_versions};
use super::{CandidateError, CandidateScope, PublishedVersion, VersionQuery};

const FORGE_PLAN_PAGES: usize = 4;

/// Exact-game mod versions that can be considered for an installation plan.
pub async fn compatible_versions(
    modrinth: Option<&impl ModrinthCatalog>,
    curseforge: &impl CurseForgeCatalog,
    project: &ProjectRef,
    target: &Target,
) -> Result<Vec<PublishedVersion>, CandidateError> {
    let query = VersionQuery {
        scope: CandidateScope::Compatible,
        minecraft: None,
        next: None,
    };
    let target = target.for_installed(Channel::Alpha);
    match project.platform().ok_or(CandidateError::UnknownProject)? {
        Platform::Modrinth => {
            let (items, _) = modrinth_versions(
                modrinth.ok_or(CandidateError::UnknownProject)?,
                project,
                Some(&target),
                query,
            )
            .await?;
            Ok(items
                .into_iter()
                .filter(|item| item.compatible)
                .map(|item| item.version)
                .collect())
        }
        Platform::CurseForge => Ok(forge_plan_versions(curseforge, project, &target, query).await?),
    }
}

async fn forge_plan_versions(
    catalog: &impl CurseForgeCatalog,
    project: &ProjectRef,
    target: &Target,
    mut query: VersionQuery,
) -> Result<Vec<PublishedVersion>, cf::CatalogError> {
    let mut unique = BTreeMap::new();
    for _ in 0..FORGE_PLAN_PAGES {
        let (items, next) = curseforge_versions(catalog, project, Some(target), query).await?;
        for item in items.into_iter().filter(|item| item.compatible) {
            merge_version(&mut unique, item);
        }
        let Some(next) = next else { break };
        query = VersionQuery {
            scope: CandidateScope::Compatible,
            minecraft: None,
            next: Some(next),
        };
    }
    Ok(unique.into_values().map(|item| item.version).collect())
}
