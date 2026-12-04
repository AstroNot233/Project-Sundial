// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::time::Duration;

use axlauncher_event::{Delivery, EventId, EventOrigin, EventScope, Reservation, ReserveError};
use tokio::sync::oneshot;

use crate::desktop::events::publish_reserved;

use super::{
    ContentError, ContentFailure, ContentInstance, ContentOperationKind, ContentOperationTerminal,
    DesktopContent, OperationError, OperationOutcome, RefreshMode, round, runtime,
    tasks::DirectoryHold,
};

mod download_task;
mod remove;
mod set_enabled;
mod switch;
mod upgrade;
pub use axlauncher_state::profile::{BackupOutcome, ContentRemoval, RemovedContent};
pub use remove::{RemovalItem, RemovalOutcome, RemovalReport};

/// The public terminal identity and private result of an admitted mutation.
pub struct ContentOperation<R> {
    pub terminal: EventId,
    result: oneshot::Receiver<Result<R, OperationError>>,
}

impl<R> ContentOperation<R> {
    pub async fn result(self) -> Result<R, OperationError> {
        self.result.await.map_err(|_| OperationError::Runtime)?
    }
}

impl OperationError {
    fn outcome(self) -> OperationOutcome {
        match self {
            Self::Closed | Self::Cancelled => OperationOutcome::Canceled,
            Self::InstanceChanged => OperationOutcome::Failed(ContentFailure::InstanceChanged),
            _ => OperationOutcome::Failed(ContentFailure::InventoryUnavailable),
        }
    }
}

fn operation_error(error: ContentError) -> OperationError {
    match error {
        ContentError::InstanceChanged => OperationError::InstanceChanged,
        _ => OperationError::Runtime,
    }
}

impl DesktopContent {
    fn operate<R, F>(
        &self,
        instance: &ContentInstance,
        kind: ContentOperationKind,
        work: impl FnOnce(Self, ContentInstance) -> F + Send + 'static,
    ) -> Result<ContentOperation<R>, OperationError>
    where
        R: Send + 'static,
        F: Future<Output = Result<(R, OperationOutcome), OperationError>> + Send + 'static,
    {
        if !instance.belongs_to(&self.data) {
            return Err(OperationError::InstanceChanged);
        }
        let runtime = runtime().ok_or(OperationError::Runtime)?;
        let hold = self.tasks.admit_operation(instance.game_directory())?;
        let slot = self
            .bus
            .reserve(EventScope::System, Duration::ZERO)
            .map_err(|error| match error {
                ReserveError::Closed => OperationError::Closed,
                ReserveError::TimedOut => OperationError::Busy,
            })?;
        let terminal = slot.id();
        let observe = OperationObservation {
            slot: Some(slot),
            terminal: ContentOperationTerminal {
                subject: self.scope(instance),
                kind,
                outcome: OperationOutcome::Failed(ContentFailure::EndedWithoutOutcome),
                revision: self.tasks.revision(),
            },
        };
        let (reply, result) = oneshot::channel();
        let work = work(self.clone(), instance.clone());
        runtime.spawn(
            self.clone()
                .run_operation(instance.clone(), hold, observe, work, reply),
        );
        Ok(ContentOperation { terminal, result })
    }

    async fn run_operation<R>(
        self,
        instance: ContentInstance,
        hold: DirectoryHold,
        mut observe: OperationObservation,
        work: impl Future<Output = Result<(R, OperationOutcome), OperationError>>,
        reply: oneshot::Sender<Result<R, OperationError>>,
    ) {
        let tasks = Arc::clone(&self.tasks);
        let directory = instance.game_directory().to_owned();
        let result = match tokio::task::spawn_blocking(move || {
            tasks.quiesce_for_operation(&directory)
        })
        .await
        {
            Ok(Ok(())) => work.await,
            Ok(Err(error)) => Err(error),
            Err(_) => Err(OperationError::Runtime),
        };
        let (result, outcome) = match result {
            Ok((report, outcome)) => (Ok(report), outcome),
            Err(error) => (Err(error), error.outcome()),
        };
        if matches!(outcome, OperationOutcome::Completed { succeeded, .. } if succeeded > 0) {
            sync_inventory(&instance).await;
        }
        observe.terminal.outcome = outcome;
        observe.terminal.revision = self.tasks.next_revision();
        if let Some(delivery) = observe.publish()
            && let Err(error) = delivery.wait().await
        {
            tracing::warn!(%error, "content operation terminal delivery was interrupted");
        }
        drop(hold);
        if reply.send(result).is_err() {
            tracing::trace!("content operation reply receiver closed");
        }
        if let Err(error) = self.refresh(&instance, RefreshMode::Normal) {
            tracing::debug!(?error, "content metadata follow-up was not admitted");
        }
    }
}

async fn sync_inventory(instance: &ContentInstance) {
    let instance = instance.clone();
    let result = tokio::task::spawn_blocking(move || round::sync_inventory(&instance)).await;
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!(%error, "could not save changed content inventory"),
        Err(error) => tracing::warn!(%error, "content inventory task stopped"),
    }
}

struct OperationObservation {
    slot: Option<Reservation>,
    terminal: ContentOperationTerminal,
}

impl OperationObservation {
    fn publish(&mut self) -> Option<Delivery> {
        let slot = self.slot.take()?;
        let envelope = slot.envelope(EventOrigin::System, self.terminal, None);
        Some(publish_reserved(slot, envelope))
    }
}

impl Drop for OperationObservation {
    fn drop(&mut self) {
        // The bus owns delivery once published, even without a waiting receiver.
        drop(self.publish());
    }
}
