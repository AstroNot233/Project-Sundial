// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use axlauncher_content_index::{ContentIndex, Sha1};
use axlauncher_domain::{
    content::{Platform, ProjectRef, VersionRef},
    pack::PackLock,
};
use axlauncher_modpack::InstallPlan;
use axlauncher_spi::modrinth::{HashAlgorithm, Version};
use axlauncher_storage::DataDir;
use axlauncher_worker::{Cancellation, modrinth::DesktopModrinth};

use super::super::ModpackInstallError;

pub(in crate::desktop::modpacks) type Origins = BTreeMap<String, (ProjectRef, VersionRef)>;

pub(in crate::desktop::modpacks) fn fill_missing(lock: &mut PackLock, origins: &Origins) {
    for file in lock.files.values_mut().filter(|file| file.origin.is_none()) {
        file.origin = origins.get(&file.sha1.to_ascii_lowercase()).cloned();
    }
}

pub(in crate::desktop::modpacks) async fn identify_plan(
    data: &DataDir,
    plan: &mut InstallPlan,
    stop: &Cancellation,
) -> Result<(), ModpackInstallError> {
    if plan.download_origins() != axlauncher_download_spi::PackOrigins::Modrinth {
        return Ok(());
    }
    let hashes = plan.downloads().iter().filter_map(|file| file.sha1());
    let origins = resolve(data, hashes, stop).await?;
    plan.identify_downloads(|sha1| origins.get(&sha1.to_ascii_lowercase()).cloned());
    Ok(())
}

pub(in crate::desktop::modpacks) async fn resolve<'a>(
    data: &DataDir,
    hashes: impl IntoIterator<Item = &'a str>,
    stop: &Cancellation,
) -> Result<Origins, ModpackInstallError> {
    let hashes = hashes.into_iter().map(str::to_ascii_lowercase).collect();
    let (data, stop) = (data.clone(), stop.clone());
    super::super::blocking(move || resolve_on_worker(data, hashes, &stop)).await?
}

pub(in crate::desktop::modpacks) fn resolve_on_worker(
    data: DataDir,
    hashes: BTreeSet<String>,
    stop: &Cancellation,
) -> Result<Origins, ModpackInstallError> {
    if hashes.is_empty() {
        return Ok(BTreeMap::new());
    }
    crate::desktop::on_worker(async {
        tokio::select! {
            biased;
            () = stop.cancelled() => Err(axlauncher_scheduler_backend::SchedulerError::Cancelled.into()),
            result = tokio::time::timeout(Duration::from_secs(12), query(data, hashes.into_iter().collect())) => {
                result.unwrap_or_else(|_| Err("Resolving Modrinth file identities timed out.".into()))
                    .map_err(ModpackInstallError::Preparation)
            }
        }
    }).map_err(|error| ModpackInstallError::Preparation(error.to_string()))?
}

async fn query(data: DataDir, hashes: Vec<String>) -> Result<Origins, String> {
    let mut known = cached_origins(&data, &hashes)?;
    let hashes = hashes
        .into_iter()
        .filter(|hash| !known.contains_key(hash))
        .collect::<Vec<_>>();
    if hashes.is_empty() {
        return Ok(known);
    }
    let catalog = DesktopModrinth::new(data).map_err(|error| error.to_string())?;
    let results = catalog
        .versions_by_hash_batched(HashAlgorithm::Sha1, &hashes)
        .await
        .map_err(|error| error.to_string())?;
    known.extend(hashes.into_iter().filter_map(|hash| {
        let origin = checked_origin(&hash, results.get(&hash)?)?;
        Some((hash, origin))
    }));
    Ok(known)
}

fn cached_origins(data: &DataDir, hashes: &[String]) -> Result<Origins, String> {
    let parsed = hashes
        .iter()
        .map(|hash| hash.parse::<Sha1>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    let index = ContentIndex::new(data);
    let matches = index
        .session()
        .and_then(|session| session.installed_matches(&parsed))
        .map_err(|error| error.to_string())?;
    Ok(hashes
        .iter()
        .cloned()
        .zip(matches)
        .filter_map(|(hash, matched)| {
            let matched = matched.filter(|entry| entry.platform == Platform::Modrinth)?;
            Some((hash, (matched.project, matched.reference)))
        })
        .collect())
}

fn checked_origin(hash: &str, version: &Version) -> Option<(ProjectRef, VersionRef)> {
    if !version.files.iter().any(|file| {
        file.hashes
            .sha1
            .as_deref()
            .is_some_and(|value| value.eq_ignore_ascii_case(hash))
    }) {
        return None;
    }
    let project = ProjectRef::new(Platform::Modrinth, &version.project_id);
    let release = VersionRef::new(Platform::Modrinth, &version.id);
    Some((
        ProjectRef::parse(project.as_str())?,
        VersionRef::parse(release.as_str())?,
    ))
}
