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
    EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope, LifecyclePhase,
    Reservation, ReserveError,
};
use axlauncher_observability::metric;
use axlauncher_state::profile::{
    self, Game, Profile, ProfileFolderName, ProfileWriteError, StagedProfile,
};
use axlauncher_storage::{DataDir, DataPath, FolderRemoval};

use super::events::{DesktopEvents, RootEvents, RootScope, publish_reserved};

use super::instance_model::{InstanceId, InstanceRoot};

/// The fields or operation affected by an instance commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceChange {
    Created(InstanceCreation),
    Renamed {
        display_name_changed: bool,
        folder: Option<InstanceFolderMove>,
    },
    HeapChanged(Option<MaximumHeap>),
    IsolationChanged(bool),
    JavaPreferenceChanged {
        automatic: bool,
    },
    JavaCatalogChanged,
    Removed(FolderRemoval),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceCreation {
    New,
    Modpack,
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

/// A durable mutation in one profile root, ordered by its session revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceCommit {
    data_root: RootScope,
    instance: Option<InstanceId>,
    revision: u64,
    change: InstanceChange,
}

impl InstanceCommit {
    pub const fn data_root(self) -> RootScope {
        self.data_root
    }

    pub const fn instance(self) -> Option<InstanceId> {
        self.instance
    }

    pub const fn revision(self) -> u64 {
        self.revision
    }

    pub const fn change(self) -> InstanceChange {
        self.change
    }
}

/// A profile write and the reserved capacity for a possible selection it induces.
pub struct InstanceCommitted {
    commit: InstanceCommit,
    selection: Mutex<Option<InstanceSelectionSlot>>,
}

impl InstanceCommitted {
    pub const fn commit(&self) -> InstanceCommit {
        self.commit
    }

    /// The active projection consumes the slot before handing the event to its view.
    pub fn take_selection_slot(&self) -> Option<InstanceSelectionSlot> {
        self.selection
            .lock()
            .expect("instance selection slot")
            .take()
    }
}

/// The selected profile in the current desktop session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceSessionApplied(Option<InstanceId>);

impl InstanceSessionApplied {
    pub const fn selected(self) -> Option<InstanceId> {
        self.0
    }
}

impl EventPayload for InstanceCommitted {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

impl EventPayload for InstanceSessionApplied {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

/// Binds desktop instance writes to an immutable directory snapshot.
#[derive(Clone)]
pub struct DesktopInstances {
    data: DataDir,
    events: DesktopEvents,
    root: Arc<RootEvents>,
    data_root: RootScope,
}

impl DesktopInstances {
    pub fn new(data: DataDir, events: &DesktopEvents) -> Self {
        let workspace = data.path(DataPath::Workspace).to_path_buf();
        Self::bind(data, events, &workspace)
    }

    pub(super) fn bind(data: DataDir, events: &DesktopEvents, root: &Path) -> Self {
        Self {
            root: events.root_events(root),
            data_root: events.root_events(data.path(DataPath::Root)).scope(),
            data,
            events: events.clone(),
        }
    }

    pub fn scope(&self) -> EventScope {
        self.root.scope().event_scope()
    }

    pub fn data_root(&self) -> RootScope {
        self.data_root
    }

    /// A new profile is observable after its marker is committed.
    pub fn create(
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

    /// Stages content in the same profile root as its eventual publication.
    pub fn stage(&self) -> io::Result<StagedInstance> {
        Ok(StagedInstance {
            staged: StagedProfile::new(self.data.path(DataPath::Profiles))?,
            instances: self.clone(),
        })
    }

    /// Observes removal only after recycling or permanent deletion completes.
    pub fn delete(
        &self,
        directory: &Path,
        id: &str,
    ) -> Result<FolderRemoval, InstanceWriteError<io::Error>> {
        let started = Instant::now();
        let result = (|| {
            let _released = self
                .events
                .release_content(directory)
                .map_err(InstanceWriteError::Write)?;
            let commits = self.begin_change(CommitSelection::MayChange)?;
            let outcome = profile::delete_folder(&self.data, directory, id)
                .map_err(InstanceWriteError::Write)?;
            commits.publish(Some(profile_id(id)), InstanceChange::Removed(outcome));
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
                (commit, Some(InstanceSelectionSlot(selection)))
            }
        };
        Ok(InstanceCommits {
            instances: self,
            _order: self.root.order_instance_commits(),
            commit,
            selection,
        })
    }
}

impl InstanceRoot {
    /// Capacity for one selection observation on the selected instance's root.
    pub fn prepare_selection(
        &self,
        data: &DataDir,
        events: &DesktopEvents,
        previous: Option<InstanceId>,
        selected: Option<InstanceId>,
        origin: EventOrigin,
    ) -> Result<Option<InstanceSelection>, ReserveError> {
        if previous == selected {
            return Ok(None);
        }
        let slot = events.try_reserve(self.scope(data, events))?;
        let event = slot.envelope(origin, InstanceSessionApplied(selected), None);
        Ok(Some(InstanceSelection { slot, event }))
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

/// A session selection whose observation can be published after the view applies it.
pub struct InstanceSelection {
    slot: Reservation,
    event: EventEnvelope<InstanceSessionApplied>,
}

/// Capacity set aside before a profile commit that may change the view's selection.
pub struct InstanceSelectionSlot(Reservation);

impl InstanceSelectionSlot {
    pub fn applied(
        self,
        previous: Option<InstanceId>,
        selected: Option<InstanceId>,
        origin: EventOrigin,
    ) -> bool {
        if previous == selected {
            return false;
        }
        let event = self
            .0
            .envelope(origin, InstanceSessionApplied(selected), None);
        publish_reserved(self.0, event);
        true
    }
}

impl InstanceSelection {
    pub fn applied(self) {
        publish_reserved(self.slot, self.event);
    }
}

/// Staged content and the profile root that owns its final publication.
pub struct StagedInstance {
    staged: StagedProfile,
    instances: DesktopInstances,
}

impl StagedInstance {
    pub fn directory(&self) -> &Path {
        self.staged.directory()
    }

    pub fn publish_named(
        &self,
        profile: Profile,
        version_id: &str,
        folder: &ProfileFolderName,
    ) -> Result<PathBuf, InstanceWriteError<ProfileWriteError>> {
        let started = Instant::now();
        let result = (|| {
            let instance = InstanceId::from_profile(profile.id());
            let commits = self.instances.begin_change(CommitSelection::MayChange)?;
            let directory = self
                .staged
                .publish_named(profile, version_id, folder)
                .map_err(InstanceWriteError::Write)?;
            commits.publish(
                Some(instance.expect("validated profile UUID")),
                InstanceChange::Created(InstanceCreation::Modpack),
            );
            Ok(directory)
        })();
        record_storage_write(&self.instances.events, started, result.is_ok());
        result
    }
}

pub(super) struct InstanceCommits<'root> {
    instances: &'root DesktopInstances,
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
        let commit = InstanceCommit {
            data_root: self.instances.data_root,
            instance,
            revision: self.instances.root.next_instance_revision(),
            change,
        };
        let committed = InstanceCommitted {
            commit,
            selection: Mutex::new(self.selection),
        };
        let event = self.commit.envelope(EventOrigin::User, committed, None);
        self.instances
            .events
            .metrics()
            .counter(metric::INSTANCE_COMMITS)
            .inc();
        tracing::info!(
            instance_revision = commit.revision,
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
        InstanceChange::Renamed { .. } => "renamed",
        InstanceChange::HeapChanged(_) => "heap",
        InstanceChange::IsolationChanged(_) => "isolation",
        InstanceChange::JavaPreferenceChanged { .. } => "java-preference",
        InstanceChange::JavaCatalogChanged => "java-catalog",
        InstanceChange::Removed(_) => "removed",
    }
}

fn profile_id(id: &str) -> InstanceId {
    InstanceId::from_profile(id).expect("validated profile UUID")
}

#[cfg(test)]
#[path = "../../../../tests/apps/core/src/desktop/instances.rs"]
mod tests;
