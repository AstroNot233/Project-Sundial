// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop profile mutations and session selection observations.

use std::hash::{BuildHasher, RandomState};
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;
use std::{fmt, io};

use axlauncher_domain::memory::MaximumHeap;
use axlauncher_event::{
    EventCategory, EventMetadata, EventOrigin, EventPayload, EventScope, LifecyclePhase,
    Reservation, ReserveError,
};
use axlauncher_observability::metric;
use axlauncher_state::profile::{
    self, Game, Profile, ProfileFolderName, ProfileWriteError, StagedProfile,
};
use axlauncher_storage::{DataDir, DataPath, FolderRemoval};

pub use axlauncher_domain::{is_version_id, is_visible_instance_name};

use super::data::{DataRoot, GameSelection};
use super::events::{DesktopEvents, RootEvents, RootScope, publish_reserved};

use super::instance_model::{InstanceDiscovery, InstanceId, InstanceRoot, discover_root};

/// The disposition of an instance folder after a successful removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceRemoval {
    Recycled,
    PermanentlyDeleted,
}

impl From<FolderRemoval> for InstanceRemoval {
    fn from(value: FolderRemoval) -> Self {
        match value {
            FolderRemoval::Recycled => Self::Recycled,
            FolderRemoval::PermanentlyDeleted => Self::PermanentlyDeleted,
        }
    }
}

pub use super::instance_pipeline::{InstanceCommandError, InstanceRequestSettled};
pub use super::instance_selection::{
    InstanceSelection, InstanceSelectionSlot, InstanceSessionApplied,
};

/// The fields or operation affected by an instance commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceChange {
    Created(InstanceCreation),
    Installed,
    Upgraded,
    Renamed {
        display_name_changed: bool,
        folder: Option<InstanceFolderMove>,
    },
    HeapChanged(Option<MaximumHeap>),
    IsolationChanged(bool),
    PackUnlinked,
    JavaPreferenceChanged {
        automatic: bool,
    },
    JavaCatalogChanged,
    Removed(InstanceRemoval),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceCreation {
    New,
    Modpack,
    Upgrade,
}

/// Opaque folder identities distinguish rows that share a profile UUID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceFolderMove {
    source: u64,
    destination: u64,
}

impl InstanceFolderMove {
    pub(super) fn new(source: &Path, destination: &Path) -> Self {
        Self {
            source: folder_key(source),
            destination: folder_key(destination),
        }
    }

    pub fn moved_from(self, folder: &Path) -> bool {
        self.source == folder_key(folder)
    }

    pub fn moved_to(self, folder: &Path) -> bool {
        self.destination == folder_key(folder)
    }
}

fn folder_key(folder: &Path) -> u64 {
    static KEYS: OnceLock<RandomState> = OnceLock::new();
    KEYS.get_or_init(RandomState::new)
        .hash_one(folder.file_name())
}

/// A durable mutation in one profile root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceCommit {
    data_root: RootScope,
    instance: Option<InstanceId>,
    change: InstanceChange,
}

impl InstanceCommit {
    pub const fn data_root(self) -> RootScope {
        self.data_root
    }

    pub const fn instance(self) -> Option<InstanceId> {
        self.instance
    }

    pub const fn change(self) -> InstanceChange {
        self.change
    }
}

/// A profile write and the reserved capacity for a possible selection it induces.
#[derive(Clone)]
pub struct InstanceCommitted {
    commit: InstanceCommit,
    selection: Arc<Mutex<Option<InstanceSelectionSlot>>>,
    discovery: Option<Arc<InstanceDiscovery>>,
}

impl InstanceCommitted {
    pub const fn commit(&self) -> InstanceCommit {
        self.commit
    }

    pub fn discovery(&self) -> Option<Arc<InstanceDiscovery>> {
        self.discovery.clone()
    }

    /// The active projection consumes the slot before handing the event to its view.
    pub fn take_selection_slot(&self) -> Option<InstanceSelectionSlot> {
        self.selection
            .lock()
            .expect("instance selection slot")
            .take()
    }
}

impl EventPayload for InstanceCommitted {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

/// Binds desktop instance writes to an immutable directory snapshot.
#[derive(Clone)]
pub struct DesktopInstances {
    pub(super) data: DataDir,
    pub(super) events: DesktopEvents,
    root: Arc<RootEvents>,
    tree: InstanceRoot,
    data_root: RootScope,
}

impl DesktopInstances {
    pub fn submit_create(
        &self,
        name: String,
        game: impl Into<GameSelection>,
    ) -> axlauncher_scheduler_backend::Reply<PathBuf, InstanceCommandError> {
        let service = self.clone();
        let game = game.into().0;
        super::instance_pipeline::submit(&self.events, self.scope(), move || {
            service
                .create(&name, game)
                .map_err(super::instance_pipeline::edit_error)
        })
    }

    pub fn new(data: impl Into<DataRoot>, events: &DesktopEvents) -> Self {
        Self::bind(data.into().0, events, InstanceRoot::Workspace)
    }

    pub(super) fn bind(data: DataDir, events: &DesktopEvents, tree: InstanceRoot) -> Self {
        let path = match &tree {
            InstanceRoot::Workspace => data.path(DataPath::Profiles),
            InstanceRoot::Minecraft(root) => root.path(),
        };
        Self {
            root: events.profile_events(path),
            data_root: events.root_events(data.identity()).scope(),
            data,
            events: events.clone(),
            tree,
        }
    }

    pub fn scope(&self) -> EventScope {
        self.root.scope().event_scope()
    }

    pub fn data_root(&self) -> RootScope {
        self.data_root
    }

    /// A new profile is observable after its marker is committed.
    fn create(
        &self,
        name: &str,
        game: Game,
    ) -> Result<PathBuf, InstanceWriteError<ProfileWriteError>> {
        let started = Instant::now();
        let result = (|| {
            let commits = self.begin_change(CommitSelection::MayChange)?;
            let directory = profile::create(self.data.path(DataPath::Profiles), name, game)
                .map_err(InstanceWriteError::Write)?;
            let id = directory
                .file_name()
                .and_then(|name| name.to_str())
                .expect("profile UUID");
            commits.publish(
                Some(profile_id(id)),
                InstanceChange::Created(InstanceCreation::New),
            );
            Ok(directory)
        })();
        record_storage_write(&self.events, started, result.is_ok());
        result
    }

    /// Observes removal only after recycling or permanent deletion completes.
    pub fn delete(
        &self,
        directory: &Path,
        id: &str,
    ) -> Result<FolderRemoval, InstanceWriteError<io::Error>> {
        let started = Instant::now();
        let result = (|| {
            let _workspace = super::data::lock_active_workspace(&self.data)
                .map_err(|error| InstanceWriteError::Write(io::Error::other(error)))?;
            let _released = self
                .events
                .release_content(directory)
                .map_err(InstanceWriteError::Write)?;
            let commits = self.begin_change(CommitSelection::MayChange)?;
            let outcome = profile::delete_folder(&self.data, directory, id)
                .map_err(InstanceWriteError::Write)?;
            commits.publish(
                Some(profile_id(id)),
                InstanceChange::Removed(outcome.into()),
            );
            Ok(outcome)
        })();
        record_storage_write(&self.events, started, result.is_ok());
        result
    }

    pub(super) fn begin_change(
        &self,
        selection: CommitSelection,
    ) -> Result<InstanceCommits<'_>, ReserveError> {
        let (commit, selection) = match selection {
            CommitSelection::Preserve => (self.events.reserve(self.scope())?, None),
            CommitSelection::MayChange => {
                let [commit, selection] = self.events.reserve_pair(self.scope())?;
                (
                    commit,
                    Some(InstanceSelectionSlot::from_reservation(selection)),
                )
            }
        };
        Ok(InstanceCommits {
            data: &self.data,
            events: &self.events,
            root: &self.root,
            tree: &self.tree,
            data_root: self.data_root,
            _order: self.root.order_instance_commits(),
            commit,
            selection,
        })
    }
}

#[derive(Debug)]
pub enum InstanceWriteError<E> {
    Admission(ReserveError),
    Write(E),
}

impl<E: fmt::Display> fmt::Display for InstanceWriteError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Admission(error) => error.fmt(formatter),
            Self::Write(error) => error.fmt(formatter),
        }
    }
}

impl<E: std::error::Error> std::error::Error for InstanceWriteError<E> {}

impl<E> From<ReserveError> for InstanceWriteError<E> {
    fn from(error: ReserveError) -> Self {
        Self::Admission(error)
    }
}

impl DesktopInstances {
    pub(super) fn publish_staged(
        &self,
        staged: &StagedProfile,
        profile: Profile,
        version_id: &str,
        folder: &ProfileFolderName,
        cause: Option<&EventMetadata>,
        pack_lock: Option<&axlauncher_domain::pack::PackLock>,
    ) -> Result<PathBuf, InstanceWriteError<ProfileWriteError>> {
        let started = Instant::now();
        let result = (|| {
            let instance = InstanceId::from_profile(profile.id());
            let commits = self.begin_change(CommitSelection::MayChange)?;
            let directory = staged
                .publish_named(profile, version_id, folder, pack_lock)
                .map_err(InstanceWriteError::Write)?;
            commits.publish_caused(
                Some(instance.expect("validated profile UUID")),
                InstanceChange::Created(InstanceCreation::Modpack),
                cause,
            );
            Ok(directory)
        })();
        record_storage_write(&self.events, started, result.is_ok());
        result
    }
}

pub(super) struct InstanceCommits<'root> {
    data: &'root DataDir,
    events: &'root DesktopEvents,
    root: &'root RootEvents,
    tree: &'root InstanceRoot,
    data_root: RootScope,
    _order: MutexGuard<'root, ()>,
    commit: Reservation,
    selection: Option<InstanceSelectionSlot>,
}

pub(super) enum CommitSelection {
    MayChange,
    Preserve,
}

impl InstanceCommits<'_> {
    pub(super) fn publish(self, instance: Option<InstanceId>, change: InstanceChange) {
        self.publish_caused(instance, change, None);
    }

    pub(super) fn publish_caused(
        self,
        instance: Option<InstanceId>,
        change: InstanceChange,
        cause: Option<&EventMetadata>,
    ) {
        let commit = InstanceCommit {
            data_root: self.data_root,
            instance,
            change,
        };
        let committed = InstanceCommitted {
            commit,
            selection: Arc::new(Mutex::new(self.selection)),
            discovery: match change {
                InstanceChange::JavaPreferenceChanged { .. }
                | InstanceChange::JavaCatalogChanged => None,
                _ => Some(Arc::new(discover_root(self.data, self.tree))),
            },
        };
        let version = self.root.advance_state_version();
        let event = self
            .commit
            .envelope(EventOrigin::User, committed, cause)
            .with_state_version(version);
        self.events
            .metrics()
            .counter(metric::INSTANCE_COMMITS)
            .inc();
        tracing::info!(
            state_version = version.get(),
            instance_change = change_kind(change),
            "instance committed"
        );
        publish_reserved(self.commit, event);
    }
}

fn record_storage_write(events: &DesktopEvents, started: Instant, success: bool) {
    let metrics = events.metrics();
    metrics
        .counter(if success {
            metric::STORAGE_COMMITS
        } else {
            metric::STORAGE_FAILURES
        })
        .inc();
    metrics
        .histogram(metric::STORAGE_DURATION)
        .observe(started.elapsed());
}

const fn change_kind(change: InstanceChange) -> &'static str {
    match change {
        InstanceChange::Created(_) => "created",
        InstanceChange::Installed => "installed",
        InstanceChange::Upgraded => "upgraded",
        InstanceChange::Renamed { .. } => "renamed",
        InstanceChange::HeapChanged(_) => "heap",
        InstanceChange::IsolationChanged(_) => "isolation",
        InstanceChange::PackUnlinked => "pack-unlinked",
        InstanceChange::JavaPreferenceChanged { .. } => "java-preference",
        InstanceChange::JavaCatalogChanged => "java-catalog",
        InstanceChange::Removed(_) => "removed",
    }
}

fn profile_id(id: &str) -> InstanceId {
    InstanceId::from_profile(id).expect("validated profile UUID")
}

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/desktop/instances.rs"]
mod tests;
