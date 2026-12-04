// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use axlauncher_content_index::{Cache, ContentPath};
use axlauncher_event::{Delivery, EventId, EventOrigin, EventScope, Reservation, ReserveError};
use axlauncher_state::profile::{self, ContentFileStamp, ResourceKind};
use tokio::sync::oneshot;

use crate::desktop::events::publish_reserved;

use super::{
    ContentEntry, ContentError, ContentFailure, ContentInstance, ContentOperationKind,
    ContentOperationTerminal, DesktopContent, OperationError, OperationOutcome, RefreshMode, Sha1,
    round, runtime, tasks::DirectoryHold,
};

mod remove;
mod replacement;
mod set_enabled;
mod switch;
mod upgrade;
pub use axlauncher_state::profile::{BackupOutcome, ContentRemoval, RemovedContent};
pub use remove::{RemovalItem, RemovalOutcome, RemovalReport};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentSelection {
    pub relative_path: String,
    pub sha1: Option<Sha1>,
}

impl From<&ContentEntry> for ContentSelection {
    fn from(entry: &ContentEntry) -> Self {
        Self {
            relative_path: entry.relative_path.clone(),
            sha1: entry.sha1.clone(),
        }
    }
}

impl ContentSelection {
    fn stamp(&self, cache: &Cache) -> Option<ContentFileStamp> {
        if profile::content_kind(&self.relative_path) != Some(ResourceKind::Mod) {
            return None;
        }
        let path = ContentPath::new(self.relative_path.clone()).ok()?;
        let row = cache.get(&path).filter(|row| row.sha1 == self.sha1)?;
        let duration = Duration::from_nanos(row.stamp.mtime_ns.unsigned_abs());
        let modified = if row.stamp.mtime_ns < 0 {
            UNIX_EPOCH.checked_sub(duration)
        } else {
            UNIX_EPOCH.checked_add(duration)
        }?;
        Some(ContentFileStamp {
            size: row.stamp.size,
            modified,
        })
    }
}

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
            Self::Closed => OperationOutcome::Canceled,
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
        if let Some(delivery) = observe.publish() {
            let _ = delivery.wait().await;
        }
        drop(hold);
        let _ = reply.send(result);
        if let Err(error) = self.refresh(&instance, RefreshMode::Normal) {
            tracing::debug!(?error, "content metadata follow-up was not admitted");
        }
    }
}

async fn sync_inventory(instance: &ContentInstance) {
    let instance = instance.clone();
    let result = tokio::task::spawn_blocking(move || round::sync_inventory(&instance)).await;
    if !matches!(result, Ok(Ok(()))) {
        tracing::warn!("content was changed but the local inventory could not be saved");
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
        let _ = self.publish();
    }
}
