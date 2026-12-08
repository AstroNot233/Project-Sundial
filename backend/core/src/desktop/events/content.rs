// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Background refresh and cached reads for instance content.

use std::io;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axlauncher_event::{EventBus, EventId, EventScope};
use axlauncher_state::profile::DiscoveryError;
use axlauncher_storage::DataDir;
use tokio::runtime::{Builder, Runtime};

mod adapters;
mod equivalences;
mod instance;
pub(in crate::desktop) mod instance_upgrade;
mod listing;
mod observe;
mod operations;
mod project;
#[path = "content/operations/replacement.rs"]
mod replacement;
mod round;
#[path = "content/operations/seed.rs"]
mod seed;
mod selection;
mod tasks;
pub(in crate::desktop) mod transfers;
mod versions;

pub use axlauncher_content_index::{Channel, Sha1};
pub use axlauncher_domain::ResourceKind;
pub use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
pub use axlauncher_instance_content::operations::{
    CandidateScope, DownloadSource, InstanceUpgradeMod, InstanceUpgradeModAction,
    InstanceUpgradeModReason, VersionCandidate, VersionCursor, VersionPage, VersionQuery,
};
pub use axlauncher_instance_content::{
    CatalogDetails, ContentEntry, ContentState, PackOwnership, ProjectSummary, RemoteCoverage,
    UpdateState, VersionSummary,
};
pub use axlauncher_state::profile::ContentDestination;
pub use instance::ContentInstance;
pub use listing::ContentList;
pub use observe::{
    ContentInventoryChanged, ContentMaintenanceCompleted, ContentOperationKind,
    ContentOperationTerminal, ContentRefreshEvent, ContentRefreshTerminal, ContentStage,
    OperationOutcome, RefreshKind, RefreshOutcome,
};
pub use operations::{
    BackupOutcome, ContentClient, ContentInstallReport, ContentOperation, ContentOutput,
    ContentPlan, ContentRemoval, InstalledProjects, PlanNote, PlanNoteKind, RemovalItem,
    RemovalOutcome, RemovalReport, RemovedContent, Suggestion, Unresolved, UnresolvedReason,
};
pub use selection::ContentSelection;
pub(in crate::desktop) use tasks::{ContentTasks, DirectoryHold};
pub(super) const FOLDER_RELEASE_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefreshMode {
    Normal,
    Revalidate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshTicket {
    pub terminal: EventId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RefreshError {
    #[error("an instance refresh cannot be admitted now")]
    Busy,
    #[error("the content service is closed")]
    Closed,
    #[error("the instance is no longer in the active profile directory")]
    InstanceChanged,
    #[error("the content runtime is unavailable")]
    Runtime,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum ContentError {
    #[error("the instance has changed")]
    InstanceChanged,
    #[error("the content runtime is unavailable")]
    Runtime,
    #[error("content version lookup failed: {0}")]
    Catalog(String),
    #[error("content review failed: {0}")]
    Plan(String),
    #[error(transparent)]
    Profile(Arc<DiscoveryError>),
    #[error(transparent)]
    Io(Arc<io::Error>),
}

impl From<DiscoveryError> for ContentError {
    fn from(error: DiscoveryError) -> Self {
        Self::Profile(Arc::new(error))
    }
}

impl From<io::Error> for ContentError {
    fn from(error: io::Error) -> Self {
        Self::Io(Arc::new(error))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentFailure {
    Stale,
    InstanceChanged,
    InventoryUnavailable,
    EndedWithoutOutcome,
    ProjectUnavailable,
}

impl From<ContentError> for ContentFailure {
    fn from(error: ContentError) -> Self {
        match error {
            ContentError::InstanceChanged => Self::InstanceChanged,
            ContentError::Runtime
            | ContentError::Catalog(_)
            | ContentError::Plan(_)
            | ContentError::Profile(_)
            | ContentError::Io(_) => Self::InventoryUnavailable,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OperationError {
    #[error("an instance content operation cannot be admitted now")]
    Busy,
    #[error("the content operation was cancelled")]
    Cancelled,
    #[error("the content service is closed")]
    Closed,
    #[error("the selected instance is running")]
    Running,
    #[error("the selected instance has changed")]
    InstanceChanged,
    #[error("the content operation could not finish")]
    Runtime,
    #[error("the reviewed content plan is stale")]
    Stale,
    #[error("the plan contains unresolved content")]
    Unresolved,
    #[error("a content destination is already occupied")]
    TargetExists,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SwitchReport {
    pub relative_path: Option<String>,
    pub outcome: SwitchOutcome,
    pub missing_required: Vec<ProjectRef>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SwitchOutcome {
    Replaced(BackupOutcome),
    PackOwned,
    ManualOnly,
    Changed,
    InUse,
    TargetExists,
    DownloadFailed(String),
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct UpgradeItem {
    pub relative_path: String,
    pub outcome: SwitchOutcome,
}

#[derive(Debug, PartialEq, Eq)]
pub struct UpgradeReport {
    pub items: Vec<UpgradeItem>,
    pub missing_required: Vec<ProjectRef>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SetEnabledOutcome {
    Applied,
    Changed,
    InUse,
    TargetExists,
    Failed(String),
}

/// Instance content operations bound to the active profile root.
#[derive(Clone)]
pub struct DesktopContent {
    data: DataDir,
    bus: EventBus,
    tasks: Arc<ContentTasks>,
    pipeline: operations::ContentPipeline,
    plan_events: super::DesktopEvents,
}

impl DesktopContent {
    pub fn scope(&self, instance: &ContentInstance) -> EventScope {
        self.tasks.scope(instance.directory())
    }

    pub fn running(&self, instance: &ContentInstance) -> Option<RefreshTicket> {
        self.tasks.running(instance)
    }

    pub fn refresh(
        &self,
        instance: &ContentInstance,
        mode: RefreshMode,
    ) -> Result<RefreshTicket, RefreshError> {
        if !instance.belongs_to(&self.data) {
            return Err(RefreshError::InstanceChanged);
        }
        self.tasks.refresh(&self.bus, &self.data, instance, mode)
    }

    /// Revalidates one project's metadata, update targets and icon as a unit.
    pub fn force_refresh_project(
        &self,
        instance: &ContentInstance,
        project: &ProjectRef,
    ) -> Result<RefreshTicket, RefreshError> {
        if !instance.belongs_to(&self.data) {
            return Err(RefreshError::InstanceChanged);
        }
        self.tasks
            .force_project(&self.bus, &self.data, instance, project)
    }

    /// The published inventory and current cache freshness, read without remote requests.
    pub async fn list(&self, instance: &ContentInstance) -> Result<ContentList, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        self.tasks
            .read_list(
                runtime().ok_or(ContentError::Runtime)?,
                &self.data,
                instance,
            )
            .await
    }
}

fn runtime() -> Option<&'static Runtime> {
    static RUNTIME: OnceLock<io::Result<Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            Builder::new_multi_thread()
                .worker_threads(2)
                .max_blocking_threads(4)
                .thread_name("axlauncher-content")
                .enable_all()
                .build()
        })
        .as_ref()
        .ok()
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/events/content.rs"]
mod tests;
