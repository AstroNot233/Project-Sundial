// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The settings finalizer: reserve, commit off-thread, publish once.

use std::sync::Arc;

use axlauncher_event::{Delivery, EventEnvelope, EventMetadata, Reservation, ReserveError};
use axlauncher_scheduler_backend::{DispatchObservation, Finalizer, SchedulerError};
use axlauncher_state::{self as state, SettingsData, SettingsOrigin};
use axlauncher_storage::{DataDir, DataPath};

use super::super::events::{DesktopEvents, RootEvents, fatal_delivery, publish_reserved};
use super::command::{PreparedSettings, SettingsCommand};
use super::{
    SettingsChangeView, SettingsCommandError, SettingsCommitted, SettingsOutcome,
    SettingsRequestSettled, SettingsSnapshot,
};

pub(super) struct SettingsCommit {
    pub(super) snapshot: SettingsSnapshot,
    pub(super) changed: bool,
    pub(super) view: SettingsChangeView,
}

pub(super) struct SettingsFinalizer {
    pub(super) data: DataDir,
    pub(super) root: Arc<RootEvents>,
    pub(super) events: DesktopEvents,
}

impl Finalizer<SettingsCommand> for SettingsFinalizer {
    type Slots = [Reservation; 2];
    type Committed = SettingsCommit;

    fn reserve(
        &self,
        command: &EventEnvelope<SettingsCommand>,
    ) -> Result<Self::Slots, SchedulerError> {
        self.events
            .try_reserve_pair(command.metadata().scope)
            .map_err(|error| match error {
                ReserveError::Closed => SchedulerError::Closed,
                ReserveError::TimedOut => SchedulerError::Busy,
            })
    }

    fn commit(
        &self,
        _: &EventEnvelope<SettingsCommand>,
        prepared: PreparedSettings,
    ) -> futures::future::BoxFuture<'_, Result<Self::Committed, SettingsCommandError>> {
        let root = self.data.path(DataPath::Root).to_owned();
        let view = prepared.view.clone();
        let update = {
            let mut changes = prepared.changes;
            move |data: &mut SettingsData| apply_changes(data, &mut changes)
        };
        Box::pin(async move {
            let result = tokio::task::spawn_blocking(move || state::update_settings(&root, update))
                .await
                .map_err(|_| SettingsCommandError::Scheduler(SchedulerError::Interrupted))??;
            Ok(SettingsCommit {
                snapshot: SettingsSnapshot::from_state(result.data, SettingsOrigin::Stored),
                changed: result.changed,
                view,
            })
        })
    }

    fn publish(
        &self,
        slots: Self::Slots,
        command: &EventEnvelope<SettingsCommand>,
        outcome: Result<Self::Committed, SettingsCommandError>,
    ) -> (Delivery, Result<SettingsSnapshot, SettingsCommandError>) {
        let [state_slot, terminal_slot] = slots;
        let metadata = *command.metadata();
        let (outcome, result, view) = match outcome {
            Ok(commit) if commit.changed => (
                SettingsOutcome::Committed,
                Ok(commit.snapshot),
                Some(commit.view),
            ),
            Ok(commit) => (SettingsOutcome::Unchanged, Ok(commit.snapshot), None),
            Err(error) => (SettingsOutcome::Failed, Err(error), None),
        };
        publish_state(state_slot, &metadata, &self.root, outcome, &result, view);
        let terminal = terminal_slot.envelope(
            metadata.origin,
            SettingsRequestSettled { outcome },
            Some(&metadata),
        );
        (publish_reserved(terminal_slot, terminal), result)
    }

    fn observe(&self, observation: DispatchObservation) {
        tracing::debug!(
            event_id = %observation.event_id.as_uuid(),
            handlers = observation.handlers,
            stopped = observation.stopped,
            elapsed = ?observation.elapsed,
            "settings command dispatched"
        );
    }

    fn diverged(&self, command: &EventMetadata, reason: &str) -> ! {
        fatal_delivery(command, reason)
    }
}

fn publish_state(
    state_slot: Reservation,
    metadata: &EventMetadata,
    root: &RootEvents,
    outcome: SettingsOutcome,
    result: &Result<SettingsSnapshot, SettingsCommandError>,
    view: Option<SettingsChangeView>,
) {
    let (SettingsOutcome::Committed, Ok(snapshot), Some(view)) = (outcome, result.as_ref(), view)
    else {
        drop(state_slot);
        return;
    };
    let event = state_slot.envelope(
        metadata.origin,
        SettingsCommitted {
            data_root: root.scope(),
            revision: root.next_settings_revision(),
            change: view,
            snapshot: snapshot.clone(),
        },
        Some(metadata),
    );
    drop(publish_reserved(state_slot, event));
}

fn apply_changes(data: &mut SettingsData, changes: &mut Vec<axlauncher_state::SettingsChange>) {
    changes
        .drain(..)
        .for_each(|change| data.apply_change(change));
}
