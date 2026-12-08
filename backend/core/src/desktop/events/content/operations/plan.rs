// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU16,
    sync::Arc,
    time::Duration,
};

use axlauncher_content_index::{ContentIndex, InstalledMatch, Sha1, Target};
use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase,
};
use axlauncher_instance_content::{
    file_reads::{ArchivedFile, LocalHash, read_archives},
    operations::ChannelPolicy,
    plan::{self, InstalledFile, InstalledSet, PlanRequest, PlannedInstall},
};
use axlauncher_scheduler_backend::SchedulerError;
use axlauncher_spi::modrinth::ProjectKey;
use axlauncher_state::profile::{
    ContentBasis, ContentDestination, content_basis, scan_destination,
};
use axlauncher_storage::DataDir;
use axlauncher_worker::modrinth::DesktopModrinth;
use uuid::Uuid;

use crate::desktop::curseforge::DesktopCurseForge;

use super::super::{
    ContentError, ContentInstance, DesktopContent, Platform, ProjectRef,
    adapters::{ModrinthPort, identify_archives, on_remote},
    round::scan_file,
};

pub use axlauncher_instance_content::plan::{
    PlanNote, PlanNoteKind, Suggestion, Unresolved, UnresolvedReason,
};

const PLAN_QUERY: CallbackOptions =
    CallbackOptions::new("content-plan", 0, Duration::from_secs(120));

/// A reviewed plan bound to the instance and target used for dependency resolution.
#[derive(Clone)]
pub struct ContentPlan(Arc<Plan>);

struct Plan {
    instance: ContentInstance,
    destination: ContentDestination,
    target: Target,
    resolved: plan::PlanParts<ContentBasis>,
    projects: BTreeMap<ProjectRef, String>,
}

#[cfg(test)]
#[path = "../../../../../../../tests/backend/core/src/desktop/events/content/operations/plan.rs"]
mod tests;

#[cfg(test)]
pub(super) use tests::{fixture as plan_fixture, fixture_for as plan_fixture_for};

impl ContentPlan {
    pub(super) fn placement(
        &self,
    ) -> (
        &ContentInstance,
        &ContentDestination,
        &Target,
        &ContentBasis,
    ) {
        (
            &self.0.instance,
            &self.0.destination,
            &self.0.target,
            &self.0.resolved.basis,
        )
    }
    pub(super) fn downloads(&self) -> &[PlannedInstall] {
        &self.0.resolved.install
    }
    pub fn installs(&self) -> impl Iterator<Item = (&ProjectRef, &str, &str)> {
        self.downloads().iter().map(|item| {
            (
                &item.record.project,
                item.record.label.as_str(),
                item.file_name.as_str(),
            )
        })
    }
    pub fn enables(&self) -> impl Iterator<Item = (&ProjectRef, &str)> {
        self.0
            .resolved
            .enable
            .iter()
            .map(|file| (&file.project, file.path.as_str()))
    }
    pub fn satisfied(&self) -> impl Iterator<Item = (&ProjectRef, &str)> {
        self.0
            .resolved
            .satisfied
            .iter()
            .map(|file| (&file.project, file.path.as_str()))
    }
    pub fn unresolved(&self) -> &[Unresolved] {
        &self.0.resolved.unresolved
    }
    pub fn optional(&self) -> &[Suggestion] {
        &self.0.resolved.optional
    }
    pub fn notes(&self) -> &[PlanNote] {
        &self.0.resolved.notes
    }
    pub fn total_bytes(&self) -> u64 {
        self.0.resolved.total_bytes
    }
    pub fn project_name(&self, project: &ProjectRef) -> Option<&str> {
        self.0.projects.get(project).map(String::as_str)
    }
}

#[derive(Clone)]
struct Review {
    instance: ContentInstance,
    destination: ContentDestination,
    roots: Vec<ProjectRef>,
    accepted: Vec<ProjectRef>,
}

impl EventPayload for Review {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl From<SchedulerError> for ContentError {
    fn from(error: SchedulerError) -> Self {
        Self::Plan(error.to_string())
    }
}

impl DesktopContent {
    /// Resolves a cart against the current instance and cancels pending catalog work when dropped.
    pub async fn plan(
        &self,
        instance: &ContentInstance,
        destination: ContentDestination,
        roots: Vec<ProjectRef>,
        accepted: Vec<ProjectRef>,
    ) -> Result<ContentPlan, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        let _foreground = self.tasks.hold_inspection(instance.game_directory())?;
        let data = self.data.clone();
        let request = Review {
            instance: instance.clone(),
            destination,
            roots,
            accepted,
        };
        let event = EventEnvelope::new(
            EventScope::Installation(Uuid::new_v4()),
            EventOrigin::User,
            request,
        );
        let (keep_alive, cancelled) = futures::channel::oneshot::channel::<()>();
        let result = self
            .plan_events
            .query(event, PLAN_QUERY, move |request| async move {
                tokio::select! {
                    biased;
                    _ = cancelled => Err(SchedulerError::Cancelled.into()),
                    result = on_remote(move || review(data, request)) => result,
                }
            })
            .await;
        drop(keep_alive);
        result
    }
}

async fn review(data: DataDir, request: Review) -> Result<ContentPlan, ContentError> {
    let target = request
        .instance
        .target_for(request.destination.kind())?
        .ok_or_else(|| {
            ContentError::Plan("the instance has no compatible content target".into())
        })?;
    let modrinth = DesktopModrinth::new(data.clone())
        .inspect_err(
            |error| tracing::debug!(%error, "could not open Modrinth for content planning"),
        )
        .ok();
    let client = modrinth.as_ref();
    let _lease = client.map(DesktopModrinth::hold);
    let modern = client.map(ModrinthPort);
    let providers = request
        .roots
        .iter()
        .chain(&request.accepted)
        .filter_map(ProjectRef::platform)
        .collect::<BTreeSet<_>>();
    let (basis, installed, equivalences) =
        inventory(&data, &request.instance, &request.destination, |hashes| {
            identify_archives(&data, modern.as_ref(), hashes, providers)
        })
        .await?;
    let resolved = plan::plan(
        modern.as_ref(),
        &DesktopCurseForge,
        PlanRequest {
            roots: request.roots,
            accepted_optionals: request.accepted,
            target: target.clone(),
            channel: channel(&target),
            basis,
            installed,
            equivalences,
        },
    )
    .await
    .map_err(plan_error)?;
    let resolved = resolved.into_parts();
    let projects = project_details(client, &resolved).await;
    Ok(ContentPlan(Arc::new(Plan {
        instance: request.instance,
        destination: request.destination,
        target,
        resolved,
        projects,
    })))
}

fn channel(target: &Target) -> ChannelPolicy {
    match target.channel() {
        axlauncher_content_index::Channel::Release => ChannelPolicy::Release,
        axlauncher_content_index::Channel::Beta => ChannelPolicy::Beta,
        axlauncher_content_index::Channel::Alpha => ChannelPolicy::Alpha,
    }
}

async fn project_details(
    client: Option<&DesktopModrinth>,
    plan: &plan::PlanParts<ContentBasis>,
) -> BTreeMap<ProjectRef, String> {
    let projects: BTreeSet<_> = plan
        .install
        .iter()
        .map(|item| &item.record.project)
        .chain(
            plan.enable
                .iter()
                .chain(&plan.satisfied)
                .map(|item| &item.project),
        )
        .chain(plan.optional.iter().map(|item| &item.project))
        .chain(
            plan.unresolved
                .iter()
                .filter_map(|item| item.project.as_ref()),
        )
        .collect();
    let modern: Vec<_> = projects
        .iter()
        .filter(|item| item.platform() == Some(Platform::Modrinth))
        .filter_map(|item| ProjectKey::new(item.id()).ok())
        .collect();
    let forge: Vec<_> = projects
        .iter()
        .filter(|item| item.platform() == Some(Platform::CurseForge))
        .filter_map(|item| item.id().parse().ok())
        .collect();
    let (modern, forge) = tokio::join!(modern_projects(client, &modern), forge_projects(&forge));
    modern.into_iter().chain(forge).collect()
}

async fn modern_projects(
    client: Option<&DesktopModrinth>,
    projects: &[ProjectKey],
) -> Vec<(ProjectRef, String)> {
    let Some(client) = client.filter(|_| !projects.is_empty()) else {
        return Vec::new();
    };
    match client.get_projects_batched(projects).await {
        Ok(projects) => projects
            .into_iter()
            .map(|project| {
                let reference = ProjectRef::new(Platform::Modrinth, project.id);
                (reference, project.title)
            })
            .collect(),
        Err(error) => {
            tracing::debug!(%error, "could not read Modrinth names for content review");
            Vec::new()
        }
    }
}

async fn forge_projects(projects: &[u32]) -> Vec<(ProjectRef, String)> {
    if projects.is_empty() {
        return Vec::new();
    }
    match DesktopCurseForge.get_mods(projects).await {
        Ok(projects) => projects
            .into_iter()
            .map(|project| {
                let reference = ProjectRef::new(Platform::CurseForge, project.id);
                (reference, project.name)
            })
            .collect(),
        Err(error) => {
            tracing::debug!(%error, "could not read CurseForge names for content review");
            Vec::new()
        }
    }
}

async fn inventory<F: Future<Output = Result<(), ContentError>>>(
    data: &DataDir,
    instance: &ContentInstance,
    destination: &ContentDestination,
    identify: impl FnOnce(Vec<LocalHash>) -> F,
) -> Result<(ContentBasis, InstalledSet, Vec<(ProjectRef, ProjectRef)>), ContentError> {
    let directory = instance.game_directory();
    let basis = content_basis(directory, destination).map_err(plan_error)?;
    let inventory = scan_installed(instance, destination, false).await?;
    let hashes: Vec<_> = inventory.iter().map(|file| file.sha1().clone()).collect();
    let index = ContentIndex::new(data);
    let mut matches = installed_matches(&index, &hashes)?;
    let unidentified: Vec<_> = inventory
        .iter()
        .zip(&matches)
        .filter(|(_, matched)| matched.is_none())
        .map(|(file, _)| file.local_hash(directory))
        .collect();
    if !unidentified.is_empty() {
        identify(unidentified).await?;
        matches = installed_matches(&index, &hashes)?;
    }
    if content_basis(directory, destination).map_err(plan_error)? != basis {
        return Err(plan_error("the content directory changed during review"));
    }
    let installed = inventory
        .into_iter()
        .zip(matches)
        .filter_map(|(file, matched)| Some(installed_file(file, matched?)))
        .collect();
    let pairs = super::super::equivalences::project_pairs(data).map_err(plan_error)?;
    Ok((basis, InstalledSet(installed), pairs))
}

pub(super) async fn scan_installed(
    instance: &ContentInstance,
    destination: &ContentDestination,
    enabled_only: bool,
) -> Result<Vec<ArchivedFile>, ContentError> {
    let directory = instance.game_directory();
    let cache = instance.read_cache()?;
    let files = scan_destination(directory, destination).map_err(plan_error)?;
    let files = files
        .into_iter()
        .filter_map(scan_file)
        .filter(|(_, _, enabled)| !enabled_only || *enabled);
    read_archives(directory, &cache, files)
        .await
        .map_err(plan_error)
}

fn installed_file(file: ArchivedFile, matched: InstalledMatch) -> InstalledFile {
    let (path, stamp, sha1, enabled) = file.into_parts();
    InstalledFile {
        path,
        stamp,
        sha1,
        enabled,
        project: matched.project,
        version: Some(matched.reference),
    }
}

fn installed_matches(
    index: &ContentIndex,
    hashes: &[Sha1],
) -> Result<Vec<Option<InstalledMatch>>, ContentError> {
    index
        .session()
        .and_then(|session| session.installed_matches(hashes))
        .map_err(plan_error)
}

pub(super) fn plan_error(error: impl std::fmt::Display) -> ContentError {
    ContentError::Plan(error.to_string())
}
