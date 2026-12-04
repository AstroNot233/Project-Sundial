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
    snapshot: SettingsSnapshot,
    view: SettingsChangeView,
}

pub(super) struct SettingsFinalizer {
    pub(super) data: DataDir,
    pub(super) root: Arc<RootEvents>,
    pub(super) events: DesktopEvents,
}

impl Finalizer<SettingsCommand> for SettingsFinalizer {
    type Slots = [Reservation; 2];
    type Committed = Option<SettingsCommit>;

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
        let PreparedSettings { view, mut changes } = prepared;
        let update = { move |data: &mut SettingsData| apply_changes(data, &mut changes) };
        Box::pin(async move {
            let result = tokio::task::spawn_blocking(move || state::update_settings(&root, update))
                .await
                .map_err(|_| SettingsCommandError::Scheduler(SchedulerError::Interrupted))??;
            Ok(result.changed.then(|| SettingsCommit {
                snapshot: SettingsSnapshot::from_state(result.data, SettingsOrigin::Stored),
                view,
            }))
        })
    }

    fn publish(
        &self,
        slots: Self::Slots,
        command: &EventEnvelope<SettingsCommand>,
        outcome: Result<Self::Committed, SettingsCommandError>,
    ) -> (
        Delivery,
        Result<Option<EventEnvelope<SettingsCommitted>>, SettingsCommandError>,
    ) {
        let [state_slot, terminal_slot] = slots;
        let metadata = *command.metadata();
        let result = outcome
            .map(|commit| commit.map(|commit| self.publish_state(state_slot, &metadata, commit)));
        let (outcome, version) = match &result {
            Ok(Some(state)) => (SettingsOutcome::Committed, state.metadata().state_version),
            Ok(None) => (SettingsOutcome::Unchanged, None),
            Err(_) => (SettingsOutcome::Failed, None),
        };
        let terminal = terminal_slot.envelope(
            metadata.origin,
            SettingsRequestSettled { outcome },
            Some(&metadata),
        );
        let terminal = match version {
            Some(version) => terminal.with_state_version(version),
            None => terminal,
        };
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

impl SettingsFinalizer {
    fn publish_state(
        &self,
        slot: Reservation,
        command: &EventMetadata,
        commit: SettingsCommit,
    ) -> EventEnvelope<SettingsCommitted> {
        let version = self.root.advance_state_version();
        let event = slot
            .envelope(
                command.origin,
                SettingsCommitted {
                    data_root: self.root.scope(),
                    change: commit.view,
                    snapshot: commit.snapshot,
                },
                Some(command),
            )
            .with_state_version(version);
        drop(publish_reserved(slot, event.clone()));
        event
    }
}

fn apply_changes(data: &mut SettingsData, changes: &mut Vec<axlauncher_state::SettingsChange>) {
    changes
        .drain(..)
        .for_each(|change| data.apply_change(change));
}
