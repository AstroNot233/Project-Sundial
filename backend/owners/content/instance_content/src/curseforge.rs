// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_index::{
    Channel, ContentIndex, FileRecord, Freshen, IndexError, IndexSession, InstalledMatch, Lookup,
    ProjectRecord, Sha1, Target, UpdateKey, UpdateRecord, VersionRecord,
};
use tokio_util::sync::CancellationToken;

use axlauncher_spi::curseforge::{CatalogError, File, FileHash, FileReleaseType, Mod};

use super::{RemoteCoverage, database, file_reads::LocalHash, ports::CurseForgeCatalog};

const PLATFORM: Platform = Platform::CurseForge;

mod project;
pub(crate) use project::fetch_project;
use project::target_file_ids;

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
        if locals.is_empty() {
            return Ok(());
        }
        if !catalog.configured() {
            self.skip(RemoteCoverage::CurseForgeSkipped);
            return Ok(());
        }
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
    let hashes: Vec<_> = locals.iter().map(LocalHash::digest).collect();
    let (needed, fingerprints, cached, display_only) = database(index.clone(), move |session| {
        let needed = session.lookup_needs(&hashes, PLATFORM, mode)?;
        let mut fingerprints = BTreeMap::new();
        for hash in &needed {
            let cached = session.fingerprint(hash)?;
            fingerprints.extend(cached.map(|value| (hash.clone(), value)));
        }
        let cached = session.installed_matches(&hashes)?;
        let display_only: BTreeSet<_> = hashes
            .into_iter()
            .zip(&cached)
            .filter(|(_, installed)| {
                installed
                    .as_ref()
                    .is_some_and(|entry| entry.platform == Platform::Modrinth)
            })
            .map(|(hash, _)| hash)
            .collect();
        Ok((
            needed.into_iter().collect::<BTreeSet<_>>(),
            fingerprints,
            cached,
            display_only,
        ))
    })
    .await?;
    let mut batch = Batch::default();
    batch.add_cached(cached, locals)?;
    let inputs = fingerprint_inputs(index, locals, &needed, &fingerprints, stop).await?;
    batch.identify(catalog, inputs, &display_only).await?;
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

async fn fingerprint_inputs<'a>(
    index: &ContentIndex,
    locals: &'a [LocalHash],
    needed: &BTreeSet<Sha1>,
    cached: &BTreeMap<Sha1, u32>,
    stop: &CancellationToken,
) -> Result<Vec<(&'a LocalHash, u32)>, IndexError> {
    let mut inputs = Vec::new();
    let mut computed = Vec::new();
    for file in locals.iter().filter(|file| file.is_in(needed)) {
        if let Some(fingerprint) = file.cached_fingerprint(cached) {
            inputs.push((file, fingerprint));
        } else if let Some(fingerprint) = file.fingerprint(stop).await {
            computed.push((file.digest(), fingerprint));
            inputs.push((file, fingerprint));
        }
    }
    if !computed.is_empty() {
        database(index.clone(), move |session| {
            session.store_fingerprints(&computed)
        })
        .await?;
    }
    Ok(inputs)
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
    }

    fn store(&self, index: &IndexSession<'_>) -> Result<(), IndexError> {
        index.store(&self.versions, &self.projects, &self.lookups, &self.updates)
    }

    fn add_cached(
        &mut self,
        cached: Vec<Option<InstalledMatch>>,
        locals: &[LocalHash],
    ) -> Result<(), Error> {
        let installed = cached
            .into_iter()
            .zip(locals)
            .filter_map(|(record, local)| {
                let record = record.filter(|record| record.platform == PLATFORM)?;
                let update_channel = local.is_mod().then_some(record.channel);
                Some((record.project, update_channel))
            });
        for (project, update_channel) in installed {
            self.add_installed(&project, update_channel)?;
        }
        Ok(())
    }

    fn add_installed(
        &mut self,
        project: &ProjectRef,
        update_channel: Option<Channel>,
    ) -> Result<(), CatalogError> {
        // Every match needs project metadata. Only mods contribute compatibility targets.
        self.installed
            .entry(project_id(project)?)
            .or_default()
            .extend(update_channel);
        Ok(())
    }

    async fn identify(
        &mut self,
        catalog: &impl CurseForgeCatalog,
        inputs: Vec<(&LocalHash, u32)>,
        display_only: &BTreeSet<Sha1>,
    ) -> Result<(), Error> {
        if inputs.is_empty() {
            return Ok(());
        }
        let fingerprints: Vec<_> = inputs.iter().map(|(_, fingerprint)| *fingerprint).collect();
        let matches = catalog.fingerprints(&fingerprints).await?;
        for (local, fingerprint) in inputs {
            self.accept(
                local,
                matches.get(&fingerprint).map_or(&[][..], Vec::as_slice),
                !local.is_in(display_only),
            )?;
        }
        Ok(())
    }

    fn accept(&mut self, local: &LocalHash, matches: &[File], display: bool) -> Result<(), Error> {
        let version = match_file(matches, local).map(version).transpose()?;
        self.lookups.push(Lookup {
            sha1: local.digest(),
            platform: PLATFORM,
            version: version.as_ref().map(|version| version.reference.clone()),
        });
        if let Some(version) = version {
            self.accept_display(&version, local, display)?;
            self.versions.push(version);
        }
        Ok(())
    }

    fn accept_display(
        &mut self,
        version: &VersionRecord,
        local: &LocalHash,
        display: bool,
    ) -> Result<(), CatalogError> {
        if display {
            self.add_installed(&version.project, local.is_mod().then_some(version.channel))?;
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
    exact.or_else(|| match_file_without_sha1(files, local))
}

#[axlauncher_attributes::compat(
    reason = "Match historical CurseForge file records lacking SHA-1 hashes by unique byte length",
    remove_when = "CurseForge provides SHA-1 hashes for all legacy Minecraft files"
)]
fn match_file_without_sha1<'a>(files: &'a [File], local: &LocalHash) -> Option<&'a File> {
    let mut by_length = files
        .iter()
        .filter(|file| sha1(file).is_none() && Some(file.file_length) == local.size());
    let matched = by_length.next()?;
    by_length.next().is_none().then_some(matched)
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
    let published_at = date
        .parse::<jiff::Timestamp>()
        .map_err(|_| CatalogError::InvalidResponse)?
        .as_nanosecond();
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
        files: sha1(file)
            .and_then(|hash| hash.parse().ok())
            .map(|sha1| FileRecord {
                sha1,
                sha512: None,
                url: file.download_url.clone(),
            })
            .into_iter()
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

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/instance_content/src/curseforge.rs"]
mod tests;

#[cfg(test)]
pub(crate) use tests::Fake as TestCurseForge;
