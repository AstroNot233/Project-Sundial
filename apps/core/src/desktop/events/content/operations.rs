// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use axlauncher_content_index::{Cache, ContentPath};
use axlauncher_event::{Delivery, EventId, EventOrigin, EventScope, Reservation, ReserveError};
use axlauncher_state::profile::ContentFileStamp;
use tokio::sync::oneshot;

use crate::desktop::events::publish_reserved;

use super::{
    ContentEntry, ContentFailure, ContentInstance, ContentOperationKind, ContentOperationTerminal,
    DesktopContent, OperationError, OperationOutcome, RefreshMode, Sha1, runtime,
    tasks::OperationHold, timing,
};

mod remove;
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
        let hold = self.tasks.admit_operation(instance.directory())?;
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
        hold: OperationHold,
        mut observe: OperationObservation,
        work: impl Future<Output = Result<(R, OperationOutcome), OperationError>>,
        reply: oneshot::Sender<Result<R, OperationError>>,
    ) {
        let started = Instant::now();
        let ticket = observe.slot.as_ref().expect("active operation").id();
        let tasks = Arc::clone(&self.tasks);
        let directory = instance.directory().to_owned();
        let release =
            tokio::task::spawn_blocking(move || tasks.release_operation(&directory)).await;
        timing::record(
            ticket,
            "operation.release",
            started,
            format_args!("kind={:?}", observe.terminal.kind),
        );
        let work_started = Instant::now();
        let result = match release {
            Ok(Ok(_folder)) => work.await,
            Ok(Err(_)) => Err(OperationError::InstanceChanged),
            Err(_) => Err(OperationError::Runtime),
        };
        let (result, outcome) = match result {
            Ok((report, outcome)) => (Ok(report), outcome),
            Err(error) => (Err(error), error.outcome()),
        };
        timing::record(
            ticket,
            "operation.work",
            work_started,
            format_args!("kind={:?} outcome={outcome:?}", observe.terminal.kind),
        );
        observe.terminal.outcome = outcome;
        observe.terminal.revision = self.tasks.next_revision();
        let dispatch_started = Instant::now();
        if let Some(delivery) = observe.publish() {
            let _ = delivery.wait().await;
        }
        timing::record(
            ticket,
            "operation.terminal_dispatch",
            dispatch_started,
            format_args!("revision={}", observe.terminal.revision),
        );
        drop(hold);
        let _ = reply.send(result);
        let refresh = self.refresh(&instance, RefreshMode::Normal);
        timing::record(
            ticket,
            "operation.followup",
            started,
            format_args!("refresh={refresh:?}"),
        );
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
