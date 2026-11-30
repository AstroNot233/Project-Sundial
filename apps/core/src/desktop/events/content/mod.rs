// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Background refresh and cached reads for instance content.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axlauncher_event::{EventBus, EventId, EventScope};
use axlauncher_state::profile::{DiscoveredProfile, DiscoveryError};
use axlauncher_storage::{DataDir, DataPath};
use tokio::runtime::{Builder, Runtime};

use super::DesktopEvents;

mod batches;
mod curseforge;
mod file_reads;
mod icons;
mod listing;
mod modrinth;
mod observe;
mod project;
mod remote;
mod round;
mod targets;
mod tasks;

pub use axlauncher_content_index::{Platform, ProjectRef, Sha1, VersionRef};
pub use listing::{CatalogDetails, ContentEntry, ContentList, ContentState, UpdateState};
pub use observe::{
    ContentRefreshEvent, ContentRefreshTerminal, ContentStage, RefreshKind, RefreshOutcome,
    RemoteCoverage,
};
pub(super) use tasks::ContentTasks;
pub(in crate::desktop) use tasks::FolderRelease;
pub(super) const FOLDER_RELEASE_TIMEOUT: Duration = Duration::from_secs(3);

type ProjectReplacement = (
    axlauncher_content_index::ProjectRecord,
    Vec<axlauncher_content_index::VersionRecord>,
    Vec<axlauncher_content_index::UpdateRecord>,
);

/// A discovered instance directory and the portable identity observed there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentInstance {
    directory: PathBuf,
    id: String,
}

impl ContentInstance {
    pub fn new(entry: &DiscoveredProfile) -> Self {
        Self {
            directory: entry.directory.clone(),
            id: entry.profile.id().to_owned(),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    fn matches(&self, profile: &axlauncher_state::profile::Profile) -> bool {
        self.id == profile.id()
    }

    fn belongs_to(&self, data: &DataDir) -> bool {
        self.directory.parent() == Some(data.path(DataPath::Profiles))
    }
}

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

#[derive(Debug, thiserror::Error)]
pub enum ContentError {
    #[error("the instance has changed")]
    InstanceChanged,
    #[error("the content runtime is unavailable")]
    Runtime,
    #[error(transparent)]
    Profile(#[from] DiscoveryError),
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentFailure {
    InstanceChanged,
    InventoryUnavailable,
    EndedWithoutOutcome,
    ProjectUnavailable,
}

impl From<ContentError> for ContentFailure {
    fn from(error: ContentError) -> Self {
        match error {
            ContentError::InstanceChanged => Self::InstanceChanged,
            ContentError::Runtime | ContentError::Profile(_) | ContentError::Io(_) => {
                Self::InventoryUnavailable
            }
        }
    }
}

/// Instance content operations bound to the active profile root.
#[derive(Clone)]
pub struct DesktopContent {
    data: DataDir,
    bus: EventBus,
    tasks: Arc<ContentTasks>,
}

impl DesktopContent {
    pub fn new(data: DataDir, events: &DesktopEvents) -> Self {
        events.content_service(data)
    }

    pub(super) fn bind(data: DataDir, bus: EventBus, tasks: Arc<ContentTasks>) -> Self {
        Self { data, bus, tasks }
    }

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

    /// The running snapshot or persisted inventory, read without remote requests.
    pub async fn list(&self, instance: &ContentInstance) -> Result<ContentList, ContentError> {
        if !instance.belongs_to(&self.data) {
            return Err(ContentError::InstanceChanged);
        }
        let tasks = Arc::clone(&self.tasks);
        let data = self.data.clone();
        let instance = instance.clone();
        runtime()
            .ok_or(ContentError::Runtime)?
            .spawn_blocking(move || {
                tasks
                    .list(&instance)
                    .map(|list| listing::with_metadata(list, &data, &instance))
            })
            .await
            .map_err(|_| ContentError::Runtime)?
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
#[path = "../../../../../../tests/apps/core/src/desktop/events/content.rs"]
mod tests;
