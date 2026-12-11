// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use axlauncher_event::{Delivery, EventBus, EventEnvelope, EventMetadata, EventScope, Reservation};
use axlauncher_scheduler_backend::{DispatchObservation, Finalizer};
use axlauncher_storage::DataDir;
use futures::future::BoxFuture;

use crate::desktop::events::{DesktopEvents, fatal_delivery, publish_reserved};

use super::super::{
    ContentInstance, ContentInventoryChanged, ContentOperationKind, ContentOperationTerminal,
    ContentOutput, ContentTasks, DirectoryHold, OperationError, OperationOutcome, RefreshMode,
    round,
};
use super::{
    ContentWriter,
    command::{ContentCommand, Prepared, Report},
    download_task::PendingDownload,
};

pub(in crate::desktop::events::content) struct ContentFinalizer {
    events: DesktopEvents,
    bus: EventBus,
    tasks: Arc<ContentTasks>,
}

impl ContentFinalizer {
    pub(super) fn new(events: DesktopEvents, bus: EventBus, tasks: Arc<ContentTasks>) -> Self {
        Self { events, bus, tasks }
    }
}

pub(in crate::desktop::events::content) struct ContentSlots {
    terminal: Reservation,
    hold: DirectoryHold,
}

impl Finalizer<ContentCommand> for ContentFinalizer {
    type Slots = ContentSlots;
    type Committed = (Report, OperationOutcome);

    fn reserve(
        &self,
        command: &EventEnvelope<ContentCommand>,
    ) -> Result<ContentSlots, OperationError> {
        let ContentCommand { data, instance, .. } = command.payload();
        if !instance.belongs_to(data) {
            return Err(OperationError::InstanceChanged);
        }
        let hold = self.tasks.admit_operation(instance.game_directory())?;
        let terminal = self.events.try_reserve(EventScope::System)?;
        Ok(ContentSlots { terminal, hold })
    }

    fn commit(
        &self,
        command: &EventEnvelope<ContentCommand>,
        prepared: Prepared,
    ) -> BoxFuture<'_, Result<Self::Committed, OperationError>> {
        let ContentCommand { data, instance, .. } = command.payload();
        let writer = ContentWriter {
            data: data.clone(),
            tasks: Arc::clone(&self.tasks),
        };
        let instance = instance.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || commit_prepared(writer, &instance, prepared))
                .await
                .map_err(|_| OperationError::Runtime)?
        })
    }

    fn publish(
        &self,
        slots: ContentSlots,
        command: &EventEnvelope<ContentCommand>,
        outcome: Result<Self::Committed, OperationError>,
    ) -> (Delivery, Result<ContentOutput<Report>, OperationError>) {
        let ContentSlots { terminal, hold } = slots;
        let ContentCommand {
            data,
            instance,
            request,
        } = command.payload();
        let revision = self.tasks.next_revision();
        let (result, outcome) = match outcome {
            Ok((report, outcome)) => (Ok(ContentOutput { report, revision }), outcome),
            Err(error) => (Err(error), error.outcome()),
        };
        let payload = ContentOperationTerminal {
            subject: self.tasks.scope(instance.directory()),
            kind: request.kind(),
            outcome,
            revision,
        };
        let metadata = command.metadata();
        let event = terminal.envelope(metadata.origin, payload, Some(metadata));
        let delivery = publish_reserved(terminal, event);
        drop(hold);
        if matches!(outcome, OperationOutcome::Completed { succeeded, .. } if succeeded > 0) {
            self.events.publish(EventEnvelope::new(
                payload.subject,
                metadata.origin,
                ContentInventoryChanged,
            ));
        }
        if refreshes_metadata(request.kind()) {
            self.follow_up(data, instance);
        }
        (delivery, result)
    }

    fn observe(&self, observation: DispatchObservation) {
        tracing::debug!(event_id = %observation.event_id.as_uuid(), elapsed = ?observation.elapsed, "content command dispatched");
    }

    fn diverged(&self, command: &EventMetadata, reason: &str) -> ! {
        fatal_delivery(command, reason)
    }
}

impl ContentFinalizer {
    fn follow_up(&self, data: &DataDir, instance: &ContentInstance) {
        if let Err(error) = self
            .tasks
            .refresh(&self.bus, data, instance, RefreshMode::Normal)
        {
            tracing::debug!(?error, "content metadata follow-up was not admitted");
        }
    }
}

/// Enablement and removal change no remote metadata, so they skip the refresh.
fn refreshes_metadata(kind: ContentOperationKind) -> bool {
    !matches!(
        kind,
        ContentOperationKind::SetEnabled | ContentOperationKind::Remove
    )
}

fn commit_prepared(
    writer: ContentWriter,
    instance: &ContentInstance,
    prepared: Prepared,
) -> Result<(Report, OperationOutcome), OperationError> {
    if writer.tasks.is_shutting_down() {
        return Err(OperationError::Cancelled);
    }
    let (result, owner) = match prepared {
        Prepared::Install(owner, staged) => {
            let result = owner
                .begin_commit()
                .and_then(|()| writer.commit_install(instance, staged))
                .map(|(report, outcome)| (Report::Install(report), outcome));
            (result, Some(owner))
        }
        Prepared::Remove(items, mode) => (
            writer
                .remove_selected(instance, items, mode)
                .map(|(report, outcome)| (Report::Remove(report), outcome)),
            None,
        ),
        Prepared::SetEnabled(item, enabled) => (
            writer
                .set_selected_enabled(instance, item, enabled)
                .map(|(report, outcome)| (Report::SetEnabled(report), outcome)),
            None,
        ),
        Prepared::Switch(owner, staged) => {
            let result = if staged.is_ok() {
                owner.begin_commit()
            } else {
                Ok(())
            }
            .map(|()| {
                let (report, outcome) = writer.commit_switch(instance, staged.map(|file| *file));
                (Report::Switch(report), outcome)
            });
            (result, Some(owner))
        }
        Prepared::Upgrade(owner, staged) => {
            let result = owner.begin_commit().map(|()| {
                let (report, outcome) = writer.commit_upgrade(instance, staged);
                (Report::Upgrade(report), outcome)
            });
            (result, Some(owner))
        }
    };
    settle(instance, &result, owner);
    result
}

fn settle(
    instance: &ContentInstance,
    result: &Result<(Report, OperationOutcome), OperationError>,
    owner: Option<PendingDownload>,
) {
    let rescan = match result {
        Ok((Report::SetEnabled(_), _)) => false,
        Ok((_, OperationOutcome::Completed { succeeded, .. })) => *succeeded > 0,
        _ => false,
    };
    if rescan && let Err(error) = round::sync_inventory(instance) {
        tracing::warn!(%error, "could not save changed content inventory");
    }
    if let Some(owner) = owner {
        owner.finish(
            result
                .as_ref()
                .map(|(_, outcome)| *outcome)
                .map_err(|error| *error),
        );
    }
}

#[cfg(test)]
#[path = "../../../../../../../tests/backend/core/src/desktop/events/content/operations/finalize.rs"]
mod tests;
