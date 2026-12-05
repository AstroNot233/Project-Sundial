// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU16,
    sync::Arc,
    time::Duration,
};

use axlauncher_content_index::{
    ContentIndex, ContentPath, FileStamp, Target, hash_file, unix_nanos,
};
use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase,
};
use axlauncher_instance_content::{
    operations::ChannelPolicy,
    plan::{self, InstalledFile, InstalledSet, PlanRequest, PlannedInstall},
};
use axlauncher_scheduler_backend::{Reply, SchedulerError};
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
    adapters::{ModrinthPort, on_remote},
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
    projects: BTreeMap<ProjectRef, ContentPlanProject>,
}

#[cfg(test)]
#[path = "../../../../../../../tests/apps/core/src/desktop/events/content/operations/plan.rs"]
mod tests;

#[cfg(test)]
pub(super) use tests::fixture as plan_fixture;
#[cfg(test)]
pub(super) use tests::fixture_for as plan_fixture_for;

#[derive(Clone, Debug)]
pub struct ContentPlanProject {
    name: String,
    icon: Option<String>,
}

impl ContentPlanProject {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }
}

impl ContentPlan {
    pub(super) fn instance(&self) -> &ContentInstance {
        &self.0.instance
    }
    pub(super) fn destination(&self) -> &ContentDestination {
        &self.0.destination
    }
    pub(super) fn target(&self) -> &Target {
        &self.0.target
    }
    pub(super) fn basis(&self) -> &ContentBasis {
        &self.0.resolved.basis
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
    pub fn project(&self, project: &ProjectRef) -> Option<&ContentPlanProject> {
        self.0.projects.get(project)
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
    pub fn plan(
        &self,
        instance: &ContentInstance,
        destination: ContentDestination,
        roots: Vec<ProjectRef>,
        accepted: Vec<ProjectRef>,
    ) -> Reply<ContentPlan, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Reply::ready(Err(ContentError::InstanceChanged));
        }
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
        self.plan_events.query(event, PLAN_QUERY, move |request| {
            on_remote(move || review(data, request))
        })
    }
}

async fn review(data: DataDir, request: Review) -> Result<ContentPlan, ContentError> {
    let target = request
        .instance
        .target_for(request.destination.kind())?
        .ok_or_else(|| {
            ContentError::Plan("the instance has no compatible content target".into())
        })?;
    let directory = request.instance.game_directory();
    let (basis, installed, equivalences) = inventory(&data, directory, &request.destination)?;
    let modrinth =
        DesktopModrinth::new(data).map_err(|error| ContentError::Catalog(error.to_string()));
    let client = match &modrinth {
        Ok(client) => Some(client),
        Err(error) => {
            tracing::debug!(%error, "could not open Modrinth for content planning");
            None
        }
    };
    let _lease = client.map(DesktopModrinth::hold);
    let modern = client.map(ModrinthPort);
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

fn inventory(
    data: &DataDir,
    directory: &std::path::Path,
    destination: &ContentDestination,
) -> Result<(ContentBasis, InstalledSet, Vec<(ProjectRef, ProjectRef)>), ContentError> {
    let basis = content_basis(directory, destination).map_err(plan_error)?;
    let inventory = scan_destination(directory, destination)
        .map_err(plan_error)?
        .into_iter()
        .filter_map(|file| Some((ContentPath::new(file.relative_path).ok()?, file.enabled?)))
        .map(|(path, enabled)| {
            let file = hash_file(&directory.join(path.as_str()), || false).map_err(plan_error)?;
            Ok((path, file, enabled))
        })
        .collect::<Result<Vec<_>, ContentError>>()?;
    let hashes: Vec<_> = inventory
        .iter()
        .map(|(_, file, _)| file.sha1.clone())
        .collect();
    let index = ContentIndex::new(data);
    let matches = index
        .session()
        .and_then(|session| session.installed_matches(&hashes))
        .map_err(plan_error)?;
    let files = inventory
        .into_iter()
        .zip(matches)
        .filter_map(|((path, file, enabled), matched)| {
            let installed = matched?;
            let stamp = FileStamp {
                size: file.size,
                mtime_ns: unix_nanos(file.modified?)?,
            };
            Some(InstalledFile {
                path,
                enabled,
                sha1: file.sha1,
                stamp,
                project: installed.project,
                version: Some(installed.reference),
            })
        })
        .collect();
    if content_basis(directory, destination).map_err(plan_error)? != basis {
        return Err(ContentError::Plan(
            "the content directory changed during review".into(),
        ));
    }
    let mut equivalences = index
        .session()
        .and_then(|session| session.learned_equivalences())
        .map_err(plan_error)?;
    match axlauncher_content_names::NameIndex::embedded(data) {
        Ok(names) => equivalences.extend(
            names
                .pairs()
                .map(|(left, right)| (left.clone(), right.clone())),
        ),
        Err(error) => tracing::warn!(%error, "could not read curated content pairs"),
    }
    Ok((basis, InstalledSet(files), equivalences))
}

fn plan_error(error: impl std::fmt::Display) -> ContentError {
    ContentError::Plan(error.to_string())
}

async fn project_details(
    client: Option<&DesktopModrinth>,
    plan: &plan::PlanParts<ContentBasis>,
) -> BTreeMap<ProjectRef, ContentPlanProject> {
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
) -> Vec<(ProjectRef, ContentPlanProject)> {
    let Some(client) = client.filter(|_| !projects.is_empty()) else {
        return Vec::new();
    };
    match client.get_projects_batched(projects).await {
        Ok(projects) => projects
            .into_iter()
            .map(|project| {
                (
                    ProjectRef::new(Platform::Modrinth, project.id),
                    ContentPlanProject {
                        name: project.title,
                        icon: project.icon_url,
                    },
                )
            })
            .collect(),
        Err(error) => {
            tracing::debug!(%error, "could not read Modrinth names for content review");
            Vec::new()
        }
    }
}

async fn forge_projects(projects: &[u32]) -> Vec<(ProjectRef, ContentPlanProject)> {
    if projects.is_empty() {
        return Vec::new();
    }
    match DesktopCurseForge.get_mods(projects).await {
        Ok(projects) => projects
            .into_iter()
            .map(|project| {
                (
                    ProjectRef::new(Platform::CurseForge, project.id),
                    ContentPlanProject {
                        name: project.name,
                        icon: project.logo.and_then(|logo| logo.thumbnail_url),
                    },
                )
            })
            .collect(),
        Err(error) => {
            tracing::debug!(%error, "could not read CurseForge names for content review");
            Vec::new()
        }
    }
}
