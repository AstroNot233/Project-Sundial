// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Publishes committed instance changes with the smallest root update.

use std::num::NonZeroU16;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use axlauncher_event::{
    EventCategory, EventMetadata, EventOrigin, EventPayload, LifecyclePhase, Reservation,
};
use axlauncher_observability::metric;
use axlauncher_storage::DataDir;

use super::super::events::{DesktopEvents, RootEvents, RootScope, publish_reserved};
use super::super::instance_discovery::{discover_root, discover_workspace_entry};
use super::super::instance_model::{Instance, InstanceDiscovery, InstanceId, InstanceRoot};
use super::super::instance_snapshot::InstanceDirectorySnapshot;
use super::{InstanceChange, InstanceCommit, InstanceSelectionSlot};

/// The root state a commit changed, as small as the change allows.
#[derive(Clone)]
pub enum RootUpdate {
    /// One workspace instance re-read after an in-place profile edit.
    Entry {
        instance: Arc<Instance>,
        snapshot: InstanceDirectorySnapshot,
    },
    /// The whole root, read again after a structural change.
    Rescanned(Arc<InstanceDiscovery>),
}

/// A profile write and the reserved capacity for a possible selection it induces.
#[derive(Clone)]
pub struct InstanceCommitted {
    pub(super) commit: InstanceCommit,
    pub(super) selection: Arc<Mutex<Option<InstanceSelectionSlot>>>,
    pub(super) update: Option<RootUpdate>,
}

impl InstanceCommitted {
    pub const fn commit(&self) -> InstanceCommit {
        self.commit
    }

    pub fn update(&self) -> Option<RootUpdate> {
        self.update.clone()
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

pub(in crate::desktop) struct InstanceCommits<'root> {
    pub(super) data: &'root DataDir,
    pub(super) events: &'root DesktopEvents,
    pub(super) root: &'root RootEvents,
    pub(super) tree: &'root InstanceRoot,
    pub(super) data_root: RootScope,
    pub(super) _order: MutexGuard<'root, ()>,
    pub(super) commit: Reservation,
    pub(super) selection: Option<InstanceSelectionSlot>,
}

pub(in crate::desktop) enum CommitSelection {
    MayChange,
    Preserve,
}

impl InstanceCommits<'_> {
    pub(in crate::desktop) fn publish(self, instance: Option<InstanceId>, change: InstanceChange) {
        self.publish_caused(instance, change, None);
    }

    pub(in crate::desktop) fn publish_caused(
        self,
        instance: Option<InstanceId>,
        change: InstanceChange,
        cause: Option<&EventMetadata>,
    ) {
        let update = match change {
            InstanceChange::JavaPreferenceChanged { .. } | InstanceChange::JavaCatalogChanged => {
                None
            }
            _ => Some(self.rescanned()),
        };
        self.publish_update(instance, change, cause, update);
    }

    /// Publishes an edit that rewrote one workspace profile without moving it.
    pub(in crate::desktop) fn publish_in_place(
        self,
        directory: &Path,
        instance: InstanceId,
        change: InstanceChange,
    ) {
        let entry = matches!(self.tree, InstanceRoot::Workspace)
            .then(|| discover_workspace_entry(self.data, directory))
            .flatten();
        let update = match entry {
            Some((instance, snapshot)) => RootUpdate::Entry {
                instance: Arc::new(instance),
                snapshot,
            },
            None => self.rescanned(),
        };
        self.publish_update(Some(instance), change, None, Some(update));
    }

    fn rescanned(&self) -> RootUpdate {
        RootUpdate::Rescanned(Arc::new(discover_root(self.data, self.tree)))
    }

    fn publish_update(
        self,
        instance: Option<InstanceId>,
        change: InstanceChange,
        cause: Option<&EventMetadata>,
        update: Option<RootUpdate>,
    ) {
        let commit = InstanceCommit {
            data_root: self.data_root,
            instance,
            change,
        };
        let committed = InstanceCommitted {
            commit,
            selection: Arc::new(Mutex::new(self.selection)),
            update,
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
