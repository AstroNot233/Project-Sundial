// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_content_index::{
    Channel, ContentIndex, Freshen, IndexError, Lookup, Platform, ProjectRecord, ProjectRef, Sha1,
    Target, VersionRecord, VersionRef,
};
use axlauncher_spi::modrinth::{
    CatalogError, Member, Project, ProjectKey, TeamId, UpdateFilters, Version, VersionType,
};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{
    runtime::Builder,
    sync::{mpsc, oneshot},
};
use tokio_util::sync::CancellationToken;

use crate::desktop::curseforge::DesktopCurseForge;

use super::{
    RefreshMode, RemoteCoverage,
    batches::Batcher,
    curseforge,
    file_reads::LocalHash,
    ports::{CurseForgeCatalog, IconSource, ModrinthCatalog, ModrinthPort, ProjectImages},
};

const MODRINTH: Platform = Platform::Modrinth;
const UPDATE_BATCH: usize = 25;
mod project;
mod updates;
pub(super) use project::fetch_project;

#[derive(Debug, thiserror::Error)]
enum ResolveError {
    #[error(transparent)]
    Remote(#[from] CatalogError),
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error("metadata cache task ended unexpectedly")]
    Task,
}

impl From<ResolveError> for RemoteCoverage {
    fn from(error: ResolveError) -> Self {
        match error {
            ResolveError::Remote(CatalogError::RateLimited {
                retry_after_seconds,
            }) => Self::RateLimited {
                retry_after_seconds,
            },
            ResolveError::Remote(_) => Self::Offline,
            ResolveError::Index(_) | ResolveError::Task => Self::IndexUnavailable,
        }
    }
}

pub(super) fn start_desktop(
    data: DataDir,
    hashes: mpsc::UnboundedReceiver<LocalHash>,
    progress: mpsc::UnboundedSender<usize>,
    mode: RefreshMode,
    target: Option<Target>,
    stop: CancellationToken,
) -> oneshot::Receiver<RemoteCoverage> {
    let (finish, outcome) = oneshot::channel();
    // Worker adapter futures borrow the worker pipe and are confined to this thread.
    let _ = std::thread::Builder::new()
        .name("axlauncher-content-remote".into())
        .spawn(move || {
            let coverage = Builder::new_current_thread()
                .enable_all()
                .max_blocking_threads(1)
                .build()
                .map_or(RemoteCoverage::Offline, |runtime| {
                    runtime.block_on(resolve_desktop(data, hashes, progress, mode, target, stop))
                });
            let _ = finish.send(coverage);
        });
    outcome
}

async fn resolve_desktop(
    data: DataDir,
    hashes: mpsc::UnboundedReceiver<LocalHash>,
    progress: mpsc::UnboundedSender<usize>,
    mode: RefreshMode,
    target: Option<Target>,
    stop: CancellationToken,
) -> RemoteCoverage {
    let index = ContentIndex::new(&data);
    let Ok(catalog) = DesktopModrinth::new(data) else {
        return RemoteCoverage::Offline;
    };
    let _lease = catalog.hold();
    let mode = match mode {
        RefreshMode::Normal => Freshen::Expired,
        RefreshMode::Revalidate => Freshen::All,
    };
    let context = ResolveContext {
        catalog: &ModrinthPort(&catalog),
        forge: Some(&DesktopCurseForge),
        icons: &ProjectImages,
        progress: &progress,
        mode,
        target: target.as_ref(),
        stop: &stop,
    };
    resolve(index, hashes, context).await
}

async fn resolve(
    index: ContentIndex,
    mut hashes: mpsc::UnboundedReceiver<LocalHash>,
    context: ResolveContext<'_, impl ModrinthCatalog, impl CurseForgeCatalog, impl IconSource>,
) -> RemoteCoverage {
    let stop = context.stop;
    let work = resolve_batches(index, &mut hashes, context);
    tokio::select! {
        biased;
        () = stop.cancelled() => RemoteCoverage::Offline,
        result = work => result.unwrap_or_else(RemoteCoverage::from),
    }
}

struct ResolveContext<'a, M, C, I> {
    catalog: &'a M,
    forge: Option<&'a C>,
    icons: &'a I,
    progress: &'a mpsc::UnboundedSender<usize>,
    mode: Freshen,
    target: Option<&'a Target>,
    stop: &'a CancellationToken,
}

async fn resolve_batches(
    index: ContentIndex,
    hashes: &mut mpsc::UnboundedReceiver<LocalHash>,
    context: ResolveContext<'_, impl ModrinthCatalog, impl CurseForgeCatalog, impl IconSource>,
) -> Result<RemoteCoverage, ResolveError> {
    let mut batcher = Batcher::new();
    let mut seen = BTreeSet::new();
    let mut forge = curseforge::Fallback::new(context.forge);
    loop {
        let mut batch = batcher.receive(hashes).await;
        if batch.is_empty() {
            break;
        }
        batch.retain(|hash| seen.insert(hash.sha1().clone()));
        context.resolve_batch(&index, &mut forge, batch).await?;
    }
    database(index, |index| index.collect()).await?;
    Ok(forge.coverage())
}

impl<'a, M: ModrinthCatalog, C: CurseForgeCatalog, I: IconSource> ResolveContext<'a, M, C, I> {
    async fn resolve_batch(
        &self,
        index: &ContentIndex,
        forge: &mut curseforge::Fallback<'a, C>,
        locals: Vec<LocalHash>,
    ) -> Result<(), ResolveError> {
        let hashes: Vec<_> = locals.iter().map(|file| file.sha1().clone()).collect();
        resolve_batch(index, self.catalog, hashes.clone(), self.mode).await?;
        forge
            .resolve(index, locals, self.target, self.mode, self.stop)
            .await?;
        let _ = self.progress.send(hashes.len());
        if let Some(target) = self.target {
            updates::check(
                index,
                self.catalog,
                hashes.clone(),
                target.clone(),
                self.mode,
            )
            .await?;
            let _ = self.progress.send(0);
        }
        super::icons::refresh_for_hashes(index, self.icons, hashes, self.stop).await;
        let _ = self.progress.send(0);
        Ok(())
    }
}

async fn resolve_batch(
    index: &ContentIndex,
    catalog: &impl ModrinthCatalog,
    hashes: Vec<Sha1>,
    mode: Freshen,
) -> Result<(), ResolveError> {
    if hashes.is_empty() {
        return Ok(());
    }
    let (needed, projects) = database(index.clone(), move |index| {
        prior_matches(index, hashes, mode)
    })
    .await?;
    let mut batch = identify(catalog, needed, projects).await?;
    let stale = database(index.clone(), move |index| {
        stale_projects(index, &batch.projects, mode)
    })
    .await?;
    let projects = project_records(catalog, stale, &mut batch.versions).await?;
    database(index.clone(), move |index| {
        index.store(&batch.versions, &projects, &batch.lookups, &[])
    })
    .await
}

type Representatives = BTreeMap<ProjectRef, Sha1>;

async fn database<T: Send + 'static>(
    index: ContentIndex,
    operation: impl FnOnce(ContentIndex) -> Result<T, IndexError> + Send + 'static,
) -> Result<T, ResolveError> {
    tokio::task::spawn_blocking(move || operation(index))
        .await
        .map_err(|_| ResolveError::Task)?
        .map_err(Into::into)
}

fn prior_matches(
    index: ContentIndex,
    hashes: Vec<Sha1>,
    mode: Freshen,
) -> Result<(Vec<Sha1>, Representatives), IndexError> {
    index.touch(&hashes)?;
    let needed = index.lookup_needs(&hashes, MODRINTH, mode)?;
    let projects = index
        .describe(&hashes, None)?
        .into_iter()
        .zip(hashes)
        .filter_map(|(description, hash)| {
            let version = description.installed?;
            (description.platform == Some(MODRINTH)).then_some((version.project, hash))
        })
        .collect();
    Ok((needed, projects))
}

fn stale_projects(
    index: ContentIndex,
    projects: &Representatives,
    mode: Freshen,
) -> Result<Representatives, IndexError> {
    let mut stale = BTreeMap::new();
    for (project, hash) in projects {
        if index.project_needs(project, mode)? {
            stale.insert(project.clone(), hash.clone());
        }
    }
    Ok(stale)
}

struct Identified {
    projects: Representatives,
    versions: Vec<VersionRecord>,
    lookups: Vec<Lookup>,
}

async fn identify(
    catalog: &impl ModrinthCatalog,
    needed: Vec<Sha1>,
    projects: Representatives,
) -> Result<Identified, CatalogError> {
    let mut batch = Identified {
        projects,
        versions: Vec::new(),
        lookups: Vec::new(),
    };
    if needed.is_empty() {
        return Ok(batch);
    }
    let request: Vec<_> = needed.iter().map(ToString::to_string).collect();
    let mut matched = catalog.versions(&request).await?;
    for sha1 in needed {
        batch.add_match(matched.remove(sha1.as_str()), sha1)?;
    }
    Ok(batch)
}

impl Identified {
    fn add_match(&mut self, matched: Option<Version>, sha1: Sha1) -> Result<(), CatalogError> {
        let reference = match matched {
            Some(matched) => Some(self.verify_match(matched, &sha1)?),
            None => None,
        };
        self.lookups.push(Lookup {
            sha1,
            platform: MODRINTH,
            version: reference,
        });
        Ok(())
    }

    fn verify_match(&mut self, matched: Version, sha1: &Sha1) -> Result<VersionRef, CatalogError> {
        if !matched.files.iter().any(|file| {
            file.hashes
                .sha1
                .as_deref()
                .is_some_and(|hash| hash.eq_ignore_ascii_case(sha1.as_str()))
        }) {
            return Err(CatalogError::InvalidResponse);
        }
        let record = version(matched)?;
        let reference = record.reference.clone();
        self.projects
            .entry(record.project.clone())
            .or_insert_with(|| sha1.clone());
        self.versions.push(record);
        Ok(reference)
    }
}

async fn project_records(
    catalog: &impl ModrinthCatalog,
    stale: Representatives,
    versions: &mut Vec<VersionRecord>,
) -> Result<Vec<ProjectRecord>, CatalogError> {
    if stale.is_empty() {
        return Ok(Vec::new());
    }
    let keys = stale
        .keys()
        .map(|project| ProjectKey::new(project.id()))
        .collect::<Result<Vec<_>, _>>()?;
    let (projects, latest) =
        tokio::try_join!(catalog.projects(&keys), latest_versions(catalog, &stale))?;
    let authors = authors(catalog, &projects).await?;
    let mut projects: BTreeMap<_, _> = projects
        .into_iter()
        .zip(authors)
        .map(|(project, authors)| (ProjectRef::new(MODRINTH, &project.id), (project, authors)))
        .collect();
    let mut records = Vec::with_capacity(stale.len());
    for (reference, _) in stale {
        let (project, authors) = projects
            .remove(&reference)
            .ok_or(CatalogError::InvalidResponse)?;
        let latest = latest
            .get(&reference)
            .ok_or(CatalogError::InvalidResponse)?;
        records.push(ProjectRecord {
            reference,
            slug: project.slug,
            name: project.title,
            authors,
            icon_url: project.icon_url,
            latest: Some(latest.reference.clone()),
        });
    }
    versions.extend(latest.into_values());
    Ok(records)
}

async fn latest_versions(
    catalog: &impl ModrinthCatalog,
    projects: &Representatives,
) -> Result<BTreeMap<ProjectRef, VersionRecord>, CatalogError> {
    let projects: Vec<_> = projects.iter().collect();
    let mut latest = BTreeMap::new();
    for batch in projects.chunks(UPDATE_BATCH) {
        let hashes: Vec<_> = batch.iter().map(|(_, hash)| hash.to_string()).collect();
        let mut results = catalog.updates(&hashes, &UpdateFilters::default()).await?;
        for &(project, hash) in batch {
            let versions = results
                .remove(hash.as_str())
                .ok_or(CatalogError::InvalidResponse)?;
            let version = newest(versions, project, false)?.ok_or(CatalogError::InvalidResponse)?;
            latest.insert(project.clone(), version);
        }
    }
    Ok(latest)
}

pub(super) fn newest(
    versions: Vec<Version>,
    project: &ProjectRef,
    primary_only: bool,
) -> Result<Option<VersionRecord>, CatalogError> {
    versions
        .into_iter()
        .filter(|version| {
            version.project_id == project.id()
                && (!primary_only || version.files.iter().any(|file| file.primary))
        })
        .try_fold(None, |latest: Option<VersionRecord>, candidate| {
            let candidate = version(candidate)?;
            if latest
                .as_ref()
                .is_some_and(|latest| latest.published_at >= candidate.published_at)
            {
                return Ok(latest);
            }
            Ok(Some(candidate))
        })
}

fn version(version: Version) -> Result<VersionRecord, CatalogError> {
    let file = version.files.iter().find(|file| file.primary);
    let published_at = OffsetDateTime::parse(&version.date_published, &Rfc3339)
        .map_err(|_| CatalogError::InvalidResponse)?
        .unix_timestamp_nanos();
    Ok(VersionRecord {
        reference: VersionRef::new(MODRINTH, version.id),
        project: ProjectRef::new(MODRINTH, version.project_id),
        label: version.version_number,
        channel: match version.version_type {
            VersionType::Release => Channel::Release,
            VersionType::Beta => Channel::Beta,
            VersionType::Alpha => Channel::Alpha,
        },
        published_at: published_at
            .try_into()
            .map_err(|_| CatalogError::InvalidResponse)?,
        primary_sha1: file
            .and_then(|file| file.hashes.sha1.as_deref())
            .and_then(|hash| hash.parse().ok()),
        file_name: file.map(|file| file.filename.clone()),
        loaders: version.loaders,
        game_versions: version.game_versions,
    })
}

async fn authors(
    catalog: &impl ModrinthCatalog,
    projects: &[Project],
) -> Result<Vec<Vec<String>>, CatalogError> {
    let teams = projects
        .iter()
        .filter(|project| project.organization.is_none())
        .filter_map(|project| project.team.as_deref())
        .collect::<BTreeSet<_>>();
    let organizations = projects
        .iter()
        .filter_map(|project| project.organization.as_deref())
        .collect::<BTreeSet<_>>();
    let teams = teams
        .into_iter()
        .map(TeamId::new)
        .collect::<Result<Vec<_>, _>>()?;
    let organizations = organizations
        .into_iter()
        .map(ProjectKey::new)
        .collect::<Result<Vec<_>, _>>()?;
    let (teams, organizations) =
        tokio::try_join!(catalog.teams(&teams), catalog.organizations(&organizations))?;
    let teams: BTreeMap<_, _> = teams.into_iter().filter_map(team_authors).collect();
    let organizations: BTreeMap<_, _> = organizations
        .into_iter()
        .map(|organization| (organization.id, vec![organization.name]))
        .collect();
    projects
        .iter()
        .map(|project| match &project.organization {
            Some(organization) => organizations
                .get(organization)
                .cloned()
                .ok_or(CatalogError::InvalidResponse),
            None => project
                .team
                .as_ref()
                .and_then(|team| teams.get(team))
                .cloned()
                .ok_or(CatalogError::InvalidResponse),
        })
        .collect()
}

fn team_authors(mut members: Vec<Member>) -> Option<(String, Vec<String>)> {
    let team_id = members.first()?.team_id.clone();
    members.sort_by(|left, right| {
        (
            left.is_owner != Some(true),
            left.ordering.unwrap_or_default(),
            &left.user.username,
        )
            .cmp(&(
                right.is_owner != Some(true),
                right.ordering.unwrap_or_default(),
                &right.user.username,
            ))
    });
    Some((
        team_id,
        members
            .into_iter()
            .map(|member| member.user.username)
            .collect(),
    ))
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/src/desktop/events/content/modrinth.rs"]
mod tests;
