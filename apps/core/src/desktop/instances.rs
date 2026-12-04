// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop profile mutations and session selection observations.

use std::hash::{BuildHasher, RandomState};
use std::num::{NonZeroU16, NonZeroU64};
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
use uuid::Uuid;

use super::events::{DesktopEvents, RootEvents, RootScope, publish_reserved};

/// The fields or operation affected by an instance commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceChange {
    Created(InstanceCreation),
    Renamed {
        display_name_changed: bool,
        folder: Option<InstanceFolderMove>,
    },
    HeapChanged(Option<MaximumHeap>),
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

/// A durable mutation in one profile root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceCommit {
    data_root: RootScope,
    instance: Option<Uuid>,
    change: InstanceChange,
}

impl InstanceCommit {
    pub const fn data_root(self) -> RootScope {
        self.data_root
    }

    pub const fn instance(self) -> Option<Uuid> {
        self.instance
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
pub struct InstanceSessionApplied(Option<Uuid>);

impl InstanceSessionApplied {
    pub const fn selected(self) -> Option<Uuid> {
        self.0
    }
}

impl EventPayload for InstanceCommitted {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl EventPayload for InstanceSessionApplied {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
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
        Self {
            root: events.profile_events(data.path(DataPath::Profiles)),
            data_root: events.root_events(data.path(DataPath::Root)).scope(),
            data,
            events: events.clone(),
        }
    }

    pub fn scope(&self) -> EventScope {
        self.root.scope().event_scope()
    }

    /// The committed watermark used to fence an explicit session selection.
    pub fn state_version(&self) -> Option<NonZeroU64> {
        self.root.state_version()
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
            let slot = self.reserve_profile_change()?;
            let mut commits = self.order_commits();
            let directory = profile::create(self.data.path(DataPath::Profiles), name, game)
                .map_err(InstanceWriteError::Write)?;
            let id = directory
                .file_name()
                .and_then(|name| name.to_str())
                .expect("profile UUID");
            commits.publish(
                slot,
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
            let slot = self.reserve_profile_change()?;
            let mut commits = self.order_commits();
            let outcome = profile::delete_folder(&self.data, directory, id)
                .map_err(InstanceWriteError::Write)?;
            commits.publish(slot, Some(profile_id(id)), InstanceChange::Removed(outcome));
            Ok(outcome)
        })();
        record_storage_write(&self.events, started, result.is_ok());
        result
    }

    /// Observes a change the view already applied to its session selection.
    pub fn prepare_selection(
        &self,
        previous: Option<&str>,
        selected: Option<&str>,
        origin: EventOrigin,
    ) -> Result<Option<InstanceSelection>, ReserveError> {
        if previous != selected
            && let Ok(selected) = selected.map(Uuid::try_parse).transpose()
        {
            let slot = self.events.try_reserve(self.scope())?;
            let event = slot.envelope(origin, InstanceSessionApplied(selected), None);
            return Ok(Some(InstanceSelection { slot, event }));
        }
        Ok(None)
    }

    pub(super) fn reserve_change(&self) -> Result<InstanceChangeSlots, ReserveError> {
        Ok(InstanceChangeSlots {
            commit: self.events.reserve(self.scope())?,
            selection: None,
        })
    }

    pub(super) fn reserve_profile_change(&self) -> Result<InstanceChangeSlots, ReserveError> {
        let [commit, selection] = self.events.reserve_pair(self.scope())?;
        Ok(InstanceChangeSlots {
            commit,
            selection: Some(InstanceSelectionSlot(selection)),
        })
    }

    pub(super) fn order_commits(&self) -> InstanceCommits<'_> {
        InstanceCommits {
            instances: self,
            _order: self.root.order_instance_commits(),
        }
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
        previous: Option<&str>,
        selected: Option<&str>,
        origin: EventOrigin,
    ) -> bool {
        if previous == selected {
            return false;
        }
        let event = self.0.envelope(
            origin,
            InstanceSessionApplied(selected.map(profile_id)),
            None,
        );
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
            let instance = Uuid::try_parse(profile.id());
            let slot = self.instances.reserve_profile_change()?;
            let mut commits = self.instances.order_commits();
            let directory = self
                .staged
                .publish_named(profile, version_id, folder)
                .map_err(InstanceWriteError::Write)?;
            commits.publish(
                slot,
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
}

pub(super) struct InstanceChangeSlots {
    commit: Reservation,
    selection: Option<InstanceSelectionSlot>,
}

impl InstanceCommits<'_> {
    pub(super) fn publish(
        &mut self,
        slots: InstanceChangeSlots,
        instance: Option<Uuid>,
        change: InstanceChange,
    ) {
        let commit = InstanceCommit {
            data_root: self.instances.data_root,
            instance,
            change,
        };
        let committed = InstanceCommitted {
            commit,
            selection: Mutex::new(slots.selection),
        };
        let version = self.instances.root.advance_state_version();
        let event = slots
            .commit
            .envelope(EventOrigin::User, committed, None)
            .with_state_version(version);
        self.instances
            .events
            .metrics()
            .counter(metric::INSTANCE_COMMITS)
            .inc();
        tracing::info!(
            state_version = version.get(),
            instance_change = change_kind(change),
            "instance committed"
        );
        publish_reserved(slots.commit, event);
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
        InstanceChange::JavaPreferenceChanged { .. } => "java-preference",
        InstanceChange::JavaCatalogChanged => "java-catalog",
        InstanceChange::Removed(_) => "removed",
    }
}

fn profile_id(id: &str) -> Uuid {
    Uuid::try_parse(id).expect("validated profile UUID")
}

#[cfg(test)]
#[path = "../../../../tests/apps/core/src/desktop/instances.rs"]
mod tests;
