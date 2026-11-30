// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_index::{
    Channel, ContentIndex, Freshen, IndexError, Lookup, Platform, ProjectRecord, ProjectRef, Sha1,
    Target, UpdateRecord, VersionRecord, VersionRef,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio_util::sync::CancellationToken;

use crate::desktop::curseforge::{
    CatalogError, DesktopCurseForge, File, FileHash, FileReleaseType, FingerprintMatches, Mod,
};

use super::{RemoteCoverage, file_reads::LocalHash};

const PLATFORM: Platform = Platform::CurseForge;

mod project;
pub(super) use project::fetch_project;

pub(super) trait Catalog {
    fn configured(&self) -> bool;
    async fn fingerprints(&self, fingerprints: &[u32]) -> Result<FingerprintMatches, CatalogError>;
    async fn projects(&self, ids: &[u32]) -> Result<Vec<Mod>, CatalogError>;
    async fn files(&self, ids: &[u32]) -> Result<Vec<File>, CatalogError>;
}

impl Catalog for DesktopCurseForge {
    fn configured(&self) -> bool {
        self.is_configured()
    }
    async fn fingerprints(&self, fingerprints: &[u32]) -> Result<FingerprintMatches, CatalogError> {
        self.match_fingerprints(fingerprints).await
    }
    async fn projects(&self, ids: &[u32]) -> Result<Vec<Mod>, CatalogError> {
        self.get_mods(ids).await
    }
    async fn files(&self, ids: &[u32]) -> Result<Vec<File>, CatalogError> {
        self.get_files(ids).await
    }
}

pub(super) struct Fallback<'a, C> {
    catalog: Option<&'a C>,
    coverage: RemoteCoverage,
}

impl<'a, C: Catalog> Fallback<'a, C> {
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
        let missed: BTreeSet<_> = index
            .lookup_misses(&hashes, Platform::Modrinth)?
            .into_iter()
            .collect();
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
    catalog: &impl Catalog,
    locals: &[LocalHash],
    target: Option<&Target>,
    mode: Freshen,
    stop: &CancellationToken,
) -> Result<(), Error> {
    let hashes: Vec<_> = locals.iter().map(|local| local.sha1().clone()).collect();
    let necessary: BTreeSet<_> = index
        .lookup_needs(&hashes, PLATFORM, mode)?
        .into_iter()
        .collect();
    let mut batch = Batch::default();
    batch.add_cached(index, &hashes)?;
    batch
        .identify(index, catalog, locals, &necessary, stop)
        .await?;
    let projects = batch.project_requests(index, target, mode)?;
    if !projects.is_empty() {
        let result = catalog.projects(&projects).await?;
        batch
            .add_projects(index, catalog, &projects, result, target, mode)
            .await?;
    }
    batch.store(index)?;
    Ok(())
}

impl Batch {
    fn into_replacement(mut self) -> Option<super::ProjectReplacement> {
        Some((self.projects.pop()?, self.versions, self.updates))
    }

    fn store(&self, index: &ContentIndex) -> Result<(), IndexError> {
        index.store_with_fingerprints(
            &self.versions,
            &self.projects,
            &self.lookups,
            &self.updates,
            &self.fingerprints,
        )
    }

    fn add_cached(&mut self, index: &ContentIndex, hashes: &[Sha1]) -> Result<(), Error> {
        for version in index
            .describe(hashes, None)?
            .into_iter()
            .filter(|entry| entry.platform == Some(PLATFORM))
            .filter_map(|entry| entry.installed)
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
        index: &ContentIndex,
        catalog: &impl Catalog,
        locals: &[LocalHash],
        needed: &BTreeSet<Sha1>,
        stop: &CancellationToken,
    ) -> Result<(), Error> {
        let mut inputs = Vec::new();
        for file in locals.iter().filter(|file| file.is_in(needed)) {
            self.add_fingerprint(index, file, stop, &mut inputs).await?;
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
        index: &ContentIndex,
        file: &'a LocalHash,
        stop: &CancellationToken,
        inputs: &mut Vec<(&'a LocalHash, u32)>,
    ) -> Result<(), Error> {
        let fingerprint = if let Some(cached) = file.cached_fingerprint(index)? {
            Some(cached)
        } else {
            file.fingerprint(stop).await
        };
        if let Some(fingerprint) = fingerprint {
            self.fingerprints.push((file.sha1().clone(), fingerprint));
            inputs.push((file, fingerprint));
        }
        Ok(())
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

    fn project_requests(
        &self,
        index: &ContentIndex,
        target: Option<&Target>,
        mode: Freshen,
    ) -> Result<Vec<u32>, IndexError> {
        let mut requested = Vec::new();
        for (&id, channels) in &self.installed {
            let project = ProjectRef::new(PLATFORM, id);
            let stale = index.project_needs(&project, mode)?
                || !needed_targets(index, &project, target, mode, channels)?.is_empty();
            requested.extend(stale.then_some(id));
        }
        Ok(requested)
    }

    async fn add_projects(
        &mut self,
        index: &ContentIndex,
        catalog: &impl Catalog,
        requested: &[u32],
        projects: Vec<Mod>,
        target: Option<&Target>,
        mode: Freshen,
    ) -> Result<(), Error> {
        let mut projects: BTreeMap<_, _> = projects
            .into_iter()
            .map(|project| (project.id, project))
            .collect();
        for id in requested {
            let project = projects.remove(id).ok_or(CatalogError::InvalidResponse)?;
            let reference = ProjectRef::new(PLATFORM, id);
            let targets = needed_targets(index, &reference, target, mode, &self.installed[id])?;
            self.add_project(catalog, project, reference, targets)
                .await?;
        }
        Ok(())
    }

    async fn add_project(
        &mut self,
        catalog: &impl Catalog,
        project: Mod,
        reference: ProjectRef,
        targets: Vec<Target>,
    ) -> Result<(), Error> {
        for target in targets {
            let candidate = compatible(catalog, &project, &target).await?;
            self.updates.push(UpdateRecord {
                project: reference.clone(),
                target,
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

fn needed_targets(
    index: &ContentIndex,
    project: &ProjectRef,
    target: Option<&Target>,
    mode: Freshen,
    channels: &BTreeSet<Channel>,
) -> Result<Vec<Target>, IndexError> {
    let Some(target) = target else {
        return Ok(Vec::new());
    };
    let mut needed = Vec::new();
    for channel in channels {
        let target = target.for_installed(*channel);
        if index.update_needs(project, &target, mode)? {
            needed.push(target);
        }
    }
    Ok(needed)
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

fn version(file: &File) -> Result<VersionRecord, CatalogError> {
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

async fn compatible(
    catalog: &impl Catalog,
    project: &Mod,
    target: &Target,
) -> Result<Option<VersionRecord>, Error> {
    let loaders = super::targets::curseforge(target);
    let ids = compatible_ids(project, target, &loaders);
    if ids.is_empty() {
        return Ok(None);
    }
    let candidates = catalog.files(&ids).await?;
    newest(candidates.iter().filter(|file| {
        file.is_available && file.mod_id == project.id && ids.binary_search(&file.id).is_ok()
    }))
    .map_err(Into::into)
}

fn compatible_ids(project: &Mod, target: &Target, loaders: &[u8]) -> Vec<u32> {
    project
        .latest_files_indexes
        .iter()
        .filter(|entry| {
            entry.game_version == target.minecraft()
                && entry
                    .mod_loader
                    .is_some_and(|loader| loaders.contains(&loader))
                && channel(Some(entry.release_type))
                    .is_some_and(|channel| channel <= target.channel())
        })
        .map(|entry| entry.file_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/src/desktop/events/content/curseforge.rs"]
mod tests;
