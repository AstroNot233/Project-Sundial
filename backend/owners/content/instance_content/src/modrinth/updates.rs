// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::ProjectRef;
use std::collections::BTreeMap;

use axlauncher_content_index::{
    ContentIndex, Freshen, IndexError, IndexSession, Sha1, Target, UpdateKey, UpdateRecord,
};

use super::{MODRINTH, ModrinthCatalog, ResolveError, UPDATE_BATCH, newest};
use crate::{database, targets};

type Candidates = Vec<(ProjectRef, Sha1)>;

pub(crate) async fn check(
    index: &ContentIndex,
    catalog: &impl ModrinthCatalog,
    hashes: Vec<Sha1>,
    target: Target,
    mode: Freshen,
) -> Result<(), ResolveError> {
    let groups = database(index.clone(), move |index| {
        groups(&index, &hashes, &target, mode)
    })
    .await?;
    for (target, candidates) in groups {
        for batch in candidates.chunks(UPDATE_BATCH) {
            check_batch(index, catalog, &target, batch).await?;
        }
    }
    Ok(())
}

async fn check_batch(
    index: &ContentIndex,
    catalog: &impl ModrinthCatalog,
    target: &Target,
    batch: &[(ProjectRef, Sha1)],
) -> Result<(), ResolveError> {
    let (versions, updates) = fetch_batch(catalog, target, batch).await?;
    database(index.clone(), move |index| {
        index.store(&versions, &[], &[], &updates)
    })
    .await?;
    Ok(())
}

pub(super) async fn fetch_batch(
    catalog: &impl ModrinthCatalog,
    target: &Target,
    batch: &[(ProjectRef, Sha1)],
) -> Result<
    (
        Vec<axlauncher_content_index::VersionRecord>,
        Vec<UpdateRecord>,
    ),
    ResolveError,
> {
    let request: Vec<_> = batch.iter().map(|(_, sha1)| sha1.to_string()).collect();
    let mut response = catalog
        .updates(&request, &targets::modrinth(target))
        .await?;
    let mut versions = Vec::new();
    let mut updates = Vec::with_capacity(batch.len());
    for (project, sha1) in batch {
        let candidates = response.remove(sha1.as_str()).unwrap_or_default();
        let candidate = newest(candidates, project, Some(sha1))?;
        updates.push(UpdateRecord {
            key: UpdateKey::new(project.clone(), target.clone(), sha1),
            latest: candidate.as_ref().map(|version| version.reference.clone()),
        });
        versions.extend(candidate);
    }
    Ok((versions, updates))
}

fn groups(
    index: &IndexSession<'_>,
    hashes: &[Sha1],
    target: &Target,
    mode: Freshen,
) -> Result<BTreeMap<Target, Candidates>, IndexError> {
    let entries = index.installed_matches(hashes)?;
    let keys: Vec<_> = hashes
        .iter()
        .zip(entries)
        .filter_map(|(sha1, installed)| {
            let installed = installed.filter(|installed| installed.platform == MODRINTH)?;
            Some(UpdateKey::new(
                installed.project,
                target.for_installed(installed.channel),
                sha1,
            ))
        })
        .collect();
    let mut groups = BTreeMap::<Target, Candidates>::new();
    for key in index.stale_updates(&keys, mode)? {
        if let Some(sha1) = key.installed_sha1 {
            groups
                .entry(key.target)
                .or_default()
                .push((key.project, sha1));
        }
    }
    Ok(groups)
}
