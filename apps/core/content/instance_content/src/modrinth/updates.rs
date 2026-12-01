// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;

use axlauncher_content_index::{
    ContentIndex, Freshen, IndexError, IndexSession, ProjectRef, Sha1, Target, UpdateRecord,
};

use super::{MODRINTH, ModrinthCatalog, ResolveError, UPDATE_BATCH, newest};
use crate::{database, targets};

type Candidates = BTreeMap<ProjectRef, Sha1>;

pub(super) async fn check(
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
        let candidates: Vec<_> = candidates.into_iter().collect();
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
        let candidate = newest(candidates, project, true)?;
        updates.push(UpdateRecord {
            project: project.clone(),
            target: target.clone(),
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
    let entries = index.describe(hashes, None)?;
    let candidates: BTreeMap<_, _> = hashes
        .iter()
        .zip(entries)
        .filter(|(_, entry)| entry.platform == Some(MODRINTH))
        .filter_map(|(sha1, entry)| {
            let installed = entry.installed?;
            let target = target.for_installed(installed.channel);
            Some(((installed.project, target), sha1))
        })
        .rev()
        .collect();
    let keys = candidates.keys().cloned().collect::<Vec<_>>();
    let mut groups = BTreeMap::<Target, Candidates>::new();
    for (project, target) in index.stale_updates(&keys, mode)? {
        let sha1 = candidates[&(project.clone(), target.clone())].clone();
        groups.entry(target).or_default().insert(project, sha1);
    }
    Ok(groups)
}
