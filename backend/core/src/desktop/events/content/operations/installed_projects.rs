// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{collections::BTreeSet, time::Duration};

use axlauncher_content_index::{ContentIndex, Freshen, IndexError, Sha1};
use axlauncher_instance_content::file_reads::LocalHash;
use axlauncher_state::profile::{ContentDestination, content_basis};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;

use crate::desktop::curseforge::DesktopCurseForge;

use super::super::{
    ContentError, ContentInstance, DesktopContent, Platform, ProjectRef,
    adapters::{ModrinthPort, identify_archives, on_remote},
    equivalences::project_pairs,
};
use super::plan::{plan_error, scan_installed};

const LOOKUP_BUDGET: Duration = Duration::from_secs(5);
const PROVIDERS: [Platform; 2] = [Platform::Modrinth, Platform::CurseForge];

/// Confirmed enabled projects, with providers that still have unchecked local files.
pub struct InstalledProjects {
    projects: BTreeSet<ProjectRef>,
    unchecked: BTreeSet<Platform>,
}

impl InstalledProjects {
    pub fn contains(&self, project: &ProjectRef) -> bool {
        self.projects.contains(project)
    }

    pub fn has_unchecked_files(&self, platform: Platform) -> bool {
        self.unchecked.contains(&platform)
    }

    pub fn is_addable(&self, project: &ProjectRef) -> bool {
        !self.contains(project)
            && project
                .platform()
                .is_some_and(|platform| !self.has_unchecked_files(platform))
    }
}

impl DesktopContent {
    /// Reads enabled projects from the current install destination for Discover.
    pub async fn installed_projects(
        &self,
        instance: &ContentInstance,
        destination: ContentDestination,
    ) -> Result<InstalledProjects, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        let _foreground = self.tasks.hold_inspection(instance.game_directory());
        let data = self.data.clone();
        let instance = instance.clone();
        on_remote(move || inspect(data, instance, destination)).await
    }
}

async fn inspect(
    data: DataDir,
    instance: ContentInstance,
    destination: ContentDestination,
) -> Result<InstalledProjects, ContentError> {
    instance.target()?;
    let directory = instance.game_directory();
    let basis = content_basis(directory, &destination).map_err(plan_error)?;
    let archives = scan_installed(&instance, &destination).await?;
    let hashes: Vec<_> = archives
        .iter()
        .filter(|file| file.is_enabled())
        .map(|file| file.sha1().clone())
        .collect();
    let index = ContentIndex::new(&data);
    let needed = lookups_needed(&index, &hashes).map_err(plan_error)?;
    if !needed.is_empty() {
        let locals = archives
            .iter()
            .filter(|file| file.is_enabled() && needed.contains(file.sha1()))
            .map(|file| file.local_hash(directory))
            .collect();
        identify(&data, locals).await;
    }
    if content_basis(directory, &destination).map_err(plan_error)? != basis {
        return Err(plan_error(
            "the content directory changed during the installation check",
        ));
    }
    instance.target()?;
    installed_snapshot(&data, &index, &hashes).map_err(plan_error)
}

fn lookups_needed(index: &ContentIndex, hashes: &[Sha1]) -> Result<BTreeSet<Sha1>, IndexError> {
    let index = index.session()?;
    let mut needed = BTreeSet::new();
    for platform in PROVIDERS {
        if platform == Platform::Modrinth || DesktopCurseForge.is_configured() {
            needed.extend(index.lookup_needs(hashes, platform, Freshen::Expired)?);
        }
    }
    Ok(needed)
}

async fn identify(data: &DataDir, hashes: Vec<LocalHash>) {
    let catalog = DesktopModrinth::new(data.clone()).ok();
    let _lease = catalog.as_ref().map(DesktopModrinth::hold);
    let modern = catalog.as_ref().map(ModrinthPort);
    match tokio::time::timeout(
        LOOKUP_BUDGET,
        identify_archives(data, modern.as_ref(), hashes),
    )
    .await
    {
        Ok(Ok(())) => (),
        Ok(Err(error)) => {
            tracing::debug!(%error, "could not identify all installed archives for Discover");
        }
        Err(_) => tracing::debug!("installed archive lookups timed out"),
    }
}

fn installed_snapshot(
    data: &DataDir,
    index: &ContentIndex,
    hashes: &[Sha1],
) -> Result<InstalledProjects, IndexError> {
    let index = index.session()?;
    let mut projects: BTreeSet<_> = index
        .describe(hashes, None)?
        .into_iter()
        .flat_map(|entry| entry.identities)
        .collect();
    for (left, right) in project_pairs(data)? {
        if projects.contains(&left) {
            projects.insert(right);
        } else if projects.contains(&right) {
            projects.insert(left);
        }
    }
    let mut unchecked = BTreeSet::new();
    for platform in PROVIDERS {
        let needed = index.lookup_needs(hashes, platform, Freshen::Expired)?;
        let cached_misses: BTreeSet<_> = index
            .lookup_misses(&needed, platform)?
            .into_iter()
            .collect();
        if needed.iter().any(|hash| !cached_misses.contains(hash)) {
            unchecked.insert(platform);
        }
    }
    Ok(InstalledProjects {
        projects,
        unchecked,
    })
}

#[cfg(test)]
#[path = "../../../../../../../tests/backend/core/src/desktop/events/content/operations/installed_projects.rs"]
mod tests;
