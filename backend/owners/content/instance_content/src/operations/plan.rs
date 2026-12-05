// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::{ContentPath, FileStamp, Sha1, Target};
use axlauncher_domain::content::{ProjectRef, VersionRef};

use crate::{
    operations::ChannelPolicy,
    ports::{CurseForgeCatalog, ModrinthCatalog},
};

#[path = "plan/expand.rs"]
mod expand;
#[path = "plan/identity.rs"]
mod identity;
#[path = "plan/report.rs"]
mod report;
#[path = "plan/substitutes.rs"]
mod substitutes;

pub use report::{
    ContentPlan, PlanNote, PlanNoteKind, PlanParts, PlannedInstall, Suggestion, Unresolved,
    UnresolvedReason,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledFile {
    pub project: ProjectRef,
    pub version: Option<VersionRef>,
    pub sha1: Sha1,
    pub path: ContentPath,
    pub stamp: FileStamp,
    pub enabled: bool,
}

#[derive(Default)]
pub struct InstalledSet(pub Vec<InstalledFile>);

pub struct PlanRequest<B> {
    pub roots: Vec<ProjectRef>,
    pub accepted_optionals: Vec<ProjectRef>,
    pub target: Target,
    pub channel: ChannelPolicy,
    pub basis: B,
    pub installed: InstalledSet,
    pub equivalences: Vec<(ProjectRef, ProjectRef)>,
}

#[derive(Debug, thiserror::Error)]
#[error("the dependency plan exceeds its project limit")]
pub struct PlanTooLarge;

/// Resolves a bounded dependency graph against the instance inventory and target.
pub async fn plan<B>(
    modrinth: Option<&impl ModrinthCatalog>,
    curseforge: &impl CurseForgeCatalog,
    request: PlanRequest<B>,
) -> Result<ContentPlan<B>, PlanTooLarge> {
    expand::resolve(modrinth, curseforge, request).await
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/owners/content/instance_content/src/operations/plan.rs"]
mod tests;
