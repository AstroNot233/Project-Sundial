// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef};
use std::collections::BTreeMap;

use axlauncher_content_index::{Channel, Target};

use crate::ports::{CurseForgeCatalog, ModrinthCatalog};

use super::candidates::{PublishedPage, curseforge_versions, merge_version, modrinth_versions};
use super::{CandidateError, CandidateScope, PublishedVersion, VersionQuery};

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
            let catalog = modrinth.ok_or(CandidateError::UnknownProject)?;
            collect_versions(
                |query| modrinth_versions(catalog, project, Some(&target), query),
                query,
            )
            .await
            .map_err(Into::into)
        }
        Platform::CurseForge => collect_versions(
            |query| curseforge_versions(curseforge, project, Some(&target), query),
            query,
        )
        .await
        .map_err(Into::into),
    }
}

async fn collect_versions<E, F>(
    fetch: impl Fn(VersionQuery) -> F,
    mut query: VersionQuery,
) -> Result<Vec<PublishedVersion>, E>
where
    F: Future<Output = Result<PublishedPage, E>>,
{
    let mut unique = BTreeMap::new();
    loop {
        let (items, next) = fetch(query).await?;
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
