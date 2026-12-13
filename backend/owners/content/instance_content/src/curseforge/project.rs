// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{
    Channel, ContentIndex, Freshen, IndexError, IndexSession, ProjectRecord, Target, UpdateKey,
    UpdateRecord, VersionRecord,
};
use axlauncher_domain::content::ProjectRef;
use axlauncher_spi::curseforge::{CatalogError, File, Mod, ModLoaderType};
use std::collections::{BTreeMap, BTreeSet};

use super::{CurseForgeCatalog, Error, PLATFORM, channel, newest, project_id};
use crate::{ProjectReplacement, database};

pub(crate) async fn fetch_project(
    catalog: &impl CurseForgeCatalog,
    reference: ProjectRef,
    targets: Vec<Target>,
) -> Option<ProjectReplacement> {
    let id = project_id(&reference).ok()?;
    let mut records = Projects::fetch(catalog, BTreeMap::from([(id, targets)]))
        .await
        .ok()?;
    Some((records.projects.pop()?, records.versions, records.updates))
}

pub(super) async fn refresh(
    index: &ContentIndex,
    catalog: &impl CurseForgeCatalog,
    installed: BTreeMap<u32, BTreeSet<Channel>>,
    target: Option<&Target>,
    mode: Freshen,
) -> Result<(), Error> {
    if installed.is_empty() {
        return Ok(());
    }
    let target = target.cloned();
    let requested = database(index.clone(), move |index| {
        project_requests(&index, installed, target.as_ref(), mode)
    })
    .await?;
    if requested.is_empty() {
        return Ok(());
    }
    let records = Projects::fetch(catalog, requested).await?;
    database(index.clone(), move |index| {
        index.store(&records.versions, &records.projects, &[], &records.updates)
    })
    .await?;
    Ok(())
}

#[derive(Default)]
struct Projects {
    versions: Vec<VersionRecord>,
    projects: Vec<ProjectRecord>,
    updates: Vec<UpdateRecord>,
}

impl Projects {
    async fn fetch(
        catalog: &impl CurseForgeCatalog,
        requested: BTreeMap<u32, Vec<Target>>,
    ) -> Result<Self, Error> {
        let ids: Vec<_> = requested.keys().copied().collect();
        let mut projects: BTreeMap<_, _> = catalog
            .projects(&ids)
            .await?
            .into_iter()
            .map(|project| (project.id, project))
            .collect();
        let mut all_ids = BTreeSet::new();
        let mut checks = Vec::new();
        for (id, targets) in requested {
            let project = projects.remove(&id).ok_or(CatalogError::InvalidResponse)?;
            let candidates = target_file_ids(&project, targets);
            all_ids.extend(candidates.iter().flat_map(|(_, ids)| ids.iter().copied()));
            checks.push((project, candidates));
        }
        let files = if all_ids.is_empty() {
            BTreeMap::new()
        } else {
            let ids: Vec<_> = all_ids.into_iter().collect();
            catalog
                .files(&ids)
                .await?
                .into_iter()
                .map(|file| (file.id, file))
                .collect()
        };
        let mut records = Self::default();
        for (project, candidates) in checks {
            records.add(project, candidates, &files)?;
        }
        Ok(records)
    }

    fn add(
        &mut self,
        project: Mod,
        candidates: Vec<(Target, Vec<u32>)>,
        files: &BTreeMap<u32, File>,
    ) -> Result<(), CatalogError> {
        let reference = ProjectRef::new(PLATFORM, project.id);
        for (target, ids) in candidates {
            let candidate = newest(
                ids.iter()
                    .filter_map(|id| files.get(id))
                    .filter(|file| file.is_available && file.mod_id == project.id),
            )?;
            self.updates.push(UpdateRecord {
                key: UpdateKey {
                    project: reference.clone(),
                    target,
                    installed_sha1: None,
                },
                latest: candidate.as_ref().map(|version| version.reference.clone()),
            });
            self.versions.extend(candidate);
        }
        let latest = newest(
            project
                .latest_files
                .iter()
                .filter(|file| file.mod_id == project.id),
        )?;
        self.projects.push(ProjectRecord {
            reference,
            slug: project.slug,
            name: project.name,
            authors: project
                .authors
                .into_iter()
                .map(|author| author.name)
                .collect(),
            icon_url: project
                .logo
                .and_then(|logo| logo.thumbnail_url.or(Some(logo.url))),
            latest: latest.as_ref().map(|version| version.reference.clone()),
        });
        self.versions.extend(latest);
        Ok(())
    }
}

fn project_requests(
    index: &IndexSession<'_>,
    installed: BTreeMap<u32, BTreeSet<Channel>>,
    target: Option<&Target>,
    mode: Freshen,
) -> Result<BTreeMap<u32, Vec<Target>>, IndexError> {
    let projects: BTreeMap<_, _> = installed
        .into_iter()
        .map(|(id, channels)| (ProjectRef::new(PLATFORM, id), (id, channels)))
        .collect();
    let keys = projects.keys().cloned().collect::<Vec<_>>();
    let stale = index.stale_projects(&keys, mode)?;
    let mut requested: BTreeMap<_, _> = stale
        .into_iter()
        .map(|project| (projects[&project].0, Vec::new()))
        .collect();
    if let Some(target) = target {
        let pairs: Vec<_> = projects
            .iter()
            .flat_map(|(project, (_, channels))| {
                channels.iter().map(move |&channel| UpdateKey {
                    project: project.clone(),
                    target: target.for_installed(channel),
                    installed_sha1: None,
                })
            })
            .collect();
        for key in index.stale_updates(&pairs, mode)? {
            requested
                .entry(projects[&key.project].0)
                .or_default()
                .push(key.target);
        }
    }
    Ok(requested)
}

pub(super) fn compatible_ids(
    project: &Mod,
    target: &Target,
    loaders: &[ModLoaderType],
) -> Vec<u32> {
    project
        .latest_files_indexes
        .iter()
        .filter(|entry| {
            entry.game_version == target.minecraft()
                && entry
                    .mod_loader
                    .is_some_and(|loader| loaders.iter().any(|kind| *kind as u8 == loader))
                && channel(Some(entry.release_type))
                    .is_some_and(|channel| channel <= target.channel())
        })
        .map(|entry| entry.file_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn target_file_ids(project: &Mod, targets: Vec<Target>) -> Vec<(Target, Vec<u32>)> {
    targets
        .into_iter()
        .map(|target| {
            let ids = compatible_ids(project, &target, &crate::targets::curseforge(&target));
            (target, ids)
        })
        .collect()
}
