// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_index::{
    Channel, ContentIndex, Freshen, IndexError, IndexSession, InstalledMatch, Lookup, Platform,
    ProjectRecord, ProjectRef, Sha1, Target, UpdateKey, UpdateRecord, VersionRecord, VersionRef,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio_util::sync::CancellationToken;

use axlauncher_spi::curseforge::{
    CatalogError, File, FileHash, FileReleaseType, Mod, ModLoaderType,
};

use super::{RemoteCoverage, database, file_reads::LocalHash, ports::CurseForgeCatalog};

const PLATFORM: Platform = Platform::CurseForge;

mod project;
pub(crate) use project::fetch_project;

pub(super) struct Fallback<'a, C> {
    catalog: Option<&'a C>,
    coverage: RemoteCoverage,
}

impl<'a, C: CurseForgeCatalog> Fallback<'a, C> {
    pub(super) fn new(catalog: Option<&'a C>) -> Self {
        Self {
            catalog,
            coverage: RemoteCoverage::Modrinth,
        }
    }

    pub(super) fn coverage(&self) -> RemoteCoverage {
        self.coverage
    }

    pub(super) async fn resolve(
        &mut self,
        index: &ContentIndex,
        locals: Vec<LocalHash>,
        target: Option<&Target>,
        freshen: Freshen,
        stop: &CancellationToken,
    ) -> Result<(), IndexError> {
        let Some(catalog) = self.catalog else {
            return Ok(());
        };
        let hashes: Vec<_> = locals.iter().map(|local| local.sha1().clone()).collect();
        let missed: BTreeSet<_> = database(index.clone(), move |session| {
            Ok(session
                .lookup_misses(&hashes, Platform::Modrinth)?
                .into_iter()
                .collect())
        })
        .await?;
        if missed.is_empty() {
            return Ok(());
        }
        if !catalog.configured() {
            self.skip(RemoteCoverage::CurseForgeSkipped);
            return Ok(());
        }
        let locals = locals
            .into_iter()
            .filter(|local| local.is_in(&missed))
            .collect::<Vec<_>>();
        match resolve(index, catalog, &locals, target, freshen, stop).await {
            Ok(()) => self.coverage = RemoteCoverage::Complete,
            Err(Error::Remote(CatalogError::RateLimited {
                retry_after_seconds,
            })) => self.skip(RemoteCoverage::RateLimited {
                retry_after_seconds,
            }),
            Err(Error::Remote(_)) => self.skip(RemoteCoverage::CurseForgeSkipped),
            Err(Error::Index(error)) => return Err(error),
        }
        Ok(())
    }

    fn skip(&mut self, coverage: RemoteCoverage) {
        self.catalog = None;
        self.coverage = coverage;
    }
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Remote(#[from] CatalogError),
    #[error(transparent)]
    Index(#[from] IndexError),
}

#[derive(Default)]
struct Batch {
    versions: Vec<VersionRecord>,
    projects: Vec<ProjectRecord>,
    lookups: Vec<Lookup>,
    updates: Vec<UpdateRecord>,
    fingerprints: Vec<(Sha1, u32)>,
    installed: BTreeMap<u32, BTreeSet<Channel>>,
}

async fn resolve(
    index: &ContentIndex,
    catalog: &impl CurseForgeCatalog,
    locals: &[LocalHash],
    target: Option<&Target>,
    mode: Freshen,
    stop: &CancellationToken,
) -> Result<(), Error> {
    let hashes: Vec<_> = locals.iter().map(|local| local.sha1().clone()).collect();
    let (needed, fingerprints, cached) = database(index.clone(), move |session| {
        let needed = session.lookup_needs(&hashes, PLATFORM, mode)?;
        let mut fingerprints = BTreeMap::new();
        for hash in &needed {
            let cached = session.fingerprint(hash)?;
            fingerprints.extend(cached.map(|value| (hash.clone(), value)));
        }
        Ok((
            needed.into_iter().collect::<BTreeSet<_>>(),
            fingerprints,
            session.installed_matches(&hashes)?,
        ))
    })
    .await?;
    let mut batch = Batch::default();
    batch.add_cached(cached)?;
    batch
        .identify(catalog, locals, &needed, &fingerprints, stop)
        .await?;
    let requested = batch.requests(index, target, mode).await?;
    if !requested.is_empty() {
        let projects = catalog
            .projects(&requested.keys().copied().collect::<Vec<_>>())
            .await?;
        batch.add_projects(catalog, requested, projects).await?;
    }
    if batch.has_changes() {
        database(index.clone(), move |session| batch.store(&session)).await?;
    }
    Ok(())
}

impl Batch {
    fn into_replacement(mut self) -> Option<super::ProjectReplacement> {
        Some((self.projects.pop()?, self.versions, self.updates))
    }

    async fn requests(
        &mut self,
        index: &ContentIndex,
        target: Option<&Target>,
        mode: Freshen,
    ) -> Result<BTreeMap<u32, Vec<Target>>, IndexError> {
        let installed = std::mem::take(&mut self.installed);
        let target = target.cloned();
        database(index.clone(), move |session| {
            project_requests(&session, installed, target.as_ref(), mode)
        })
        .await
    }

    fn has_changes(&self) -> bool {
        !self.versions.is_empty()
            || !self.projects.is_empty()
            || !self.lookups.is_empty()
            || !self.updates.is_empty()
            || !self.fingerprints.is_empty()
    }

    fn store(&self, index: &IndexSession<'_>) -> Result<(), IndexError> {
        index.store_with_fingerprints(
            &self.versions,
            &self.projects,
            &self.lookups,
            &self.updates,
            &self.fingerprints,
        )
    }

    fn add_cached(&mut self, cached: Vec<Option<InstalledMatch>>) -> Result<(), Error> {
        for version in cached
            .into_iter()
            .flatten()
            .filter(|entry| entry.platform == PLATFORM)
        {
            self.installed
                .entry(project_id(&version.project)?)
                .or_default()
                .insert(version.channel);
        }
        Ok(())
    }

    async fn identify(
        &mut self,
        catalog: &impl CurseForgeCatalog,
        locals: &[LocalHash],
        needed: &BTreeSet<Sha1>,
        cached: &BTreeMap<Sha1, u32>,
        stop: &CancellationToken,
    ) -> Result<(), Error> {
        let mut inputs = Vec::new();
        for file in locals.iter().filter(|file| file.is_in(needed)) {
            self.add_fingerprint(file, file.cached_fingerprint(cached), stop, &mut inputs)
                .await;
        }
        if inputs.is_empty() {
            return Ok(());
        }
        let fingerprints: Vec<_> = inputs.iter().map(|(_, fingerprint)| *fingerprint).collect();
        let matches = catalog.fingerprints(&fingerprints).await?;
        for (local, fingerprint) in inputs {
            self.accept(
                local,
                matches.get(&fingerprint).map_or(&[][..], Vec::as_slice),
            )?;
        }
        Ok(())
    }

    async fn add_fingerprint<'a>(
        &mut self,
        file: &'a LocalHash,
        cached: Option<u32>,
        stop: &CancellationToken,
        inputs: &mut Vec<(&'a LocalHash, u32)>,
    ) {
        let fingerprint = match cached {
            Some(value) => Some(value),
            None => file.fingerprint(stop).await,
        };
        if let Some(fingerprint) = fingerprint {
            self.fingerprints.push((file.sha1().clone(), fingerprint));
            inputs.push((file, fingerprint));
        }
    }

    fn accept(&mut self, local: &LocalHash, matches: &[File]) -> Result<(), Error> {
        let version = match_file(matches, local).map(version).transpose()?;
        self.lookups.push(Lookup {
            sha1: local.sha1().clone(),
            platform: PLATFORM,
            version: version.as_ref().map(|version| version.reference.clone()),
        });
        if let Some(version) = version {
            self.installed
                .entry(project_id(&version.project)?)
                .or_default()
                .insert(version.channel);
            self.versions.push(version);
        }
        Ok(())
    }

    async fn add_projects(
        &mut self,
        catalog: &impl CurseForgeCatalog,
        requested: BTreeMap<u32, Vec<Target>>,
        projects: Vec<Mod>,
    ) -> Result<(), Error> {
        let mut projects: BTreeMap<_, _> = projects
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
        for (project, candidates) in checks {
            self.add_project(project, candidates, &files)?;
        }
        Ok(())
    }

    fn add_project(
        &mut self,
        project: Mod,
        candidates: Vec<(Target, Vec<u32>)>,
        files: &BTreeMap<u32, File>,
    ) -> Result<(), Error> {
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

fn project_id(project: &ProjectRef) -> Result<u32, CatalogError> {
    project
        .id()
        .parse()
        .map_err(|_| CatalogError::InvalidResponse)
}

fn match_file<'a>(files: &'a [File], local: &LocalHash) -> Option<&'a File> {
    let exact = files
        .iter()
        .find(|file| sha1(file).is_some_and(|hash| local.matches(hash)));
    exact.or_else(|| {
        let mut by_length = files
            .iter()
            .filter(|file| sha1(file).is_none() && Some(file.file_length) == local.size());
        let matched = by_length.next()?;
        by_length.next().is_none().then_some(matched)
    })
}

fn sha1(file: &File) -> Option<&str> {
    file.hashes
        .iter()
        .find(|hash| hash.algo == FileHash::SHA1)
        .map(|hash| hash.value.as_str())
}

pub(crate) fn version(file: &File) -> Result<VersionRecord, CatalogError> {
    let date = file
        .file_date
        .as_deref()
        .ok_or(CatalogError::InvalidResponse)?;
    let published_at = OffsetDateTime::parse(date, &Rfc3339)
        .map_err(|_| CatalogError::InvalidResponse)?
        .unix_timestamp_nanos();
    Ok(VersionRecord {
        reference: VersionRef::new(PLATFORM, file.id),
        project: ProjectRef::new(PLATFORM, file.mod_id),
        label: file.display_name.clone(),
        channel: channel(file.release_type).ok_or(CatalogError::InvalidResponse)?,
        published_at: published_at
            .try_into()
            .map_err(|_| CatalogError::InvalidResponse)?,
        primary_sha1: sha1(file).and_then(|hash| hash.parse().ok()),
        file_name: Some(file.file_name.clone()),
        loaders: Vec::new(),
        game_versions: file.game_versions.clone(),
        dependencies: file
            .dependencies
            .iter()
            .filter_map(crate::dependencies::curseforge)
            .collect(),
    })
}

fn newest<'a>(
    files: impl Iterator<Item = &'a File>,
) -> Result<Option<VersionRecord>, CatalogError> {
    let records = files.map(version).collect::<Result<Vec<_>, _>>()?;
    Ok(records
        .into_iter()
        .max_by_key(|version| version.published_at))
}

fn channel(release_type: Option<FileReleaseType>) -> Option<Channel> {
    match release_type? {
        FileReleaseType::Release => Some(Channel::Release),
        FileReleaseType::Beta => Some(Channel::Beta),
        FileReleaseType::Alpha => Some(Channel::Alpha),
        FileReleaseType::Unknown(_) => None,
    }
}

fn compatible_ids(project: &Mod, target: &Target, loaders: &[ModLoaderType]) -> Vec<u32> {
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
            let ids = compatible_ids(project, &target, &super::targets::curseforge(&target));
            (target, ids)
        })
        .collect()
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/content/instance_content/src/curseforge.rs"]
mod tests;
