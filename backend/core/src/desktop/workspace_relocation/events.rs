// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;
use std::time::{Duration, Instant};

use axlauncher_event::{EventCategory, EventEnvelope, EventOrigin, EventPayload, LifecyclePhase};
use axlauncher_storage::{RelocationPhase, RelocationProgress};

use super::{DesktopEvents, WorkspaceRelocationError, WorkspaceRelocationResult};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
pub use axlauncher_storage::RelocationPhase as WorkspaceRelocationPhase;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceRelocationTerminal {
    Completed,
    CleanupPending,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRelocationProgress {
    pub phase: RelocationPhase,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
}

impl From<RelocationProgress> for WorkspaceRelocationProgress {
    fn from(progress: RelocationProgress) -> Self {
        Self {
            phase: progress.phase,
            files_done: progress.files_done,
            files_total: progress.files_total,
            bytes_done: progress.bytes_done,
            bytes_total: progress.bytes_total,
        }
    }
}

impl EventPayload for WorkspaceRelocationProgress {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Progress;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRelocationSettled {
    outcome: WorkspaceRelocationTerminal,
    busy: bool,
}

impl WorkspaceRelocationSettled {
    pub fn outcome(&self) -> WorkspaceRelocationTerminal {
        self.outcome
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }
}

impl EventPayload for WorkspaceRelocationSettled {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

pub(super) fn terminal(
    result: &Result<WorkspaceRelocationResult, WorkspaceRelocationError>,
) -> WorkspaceRelocationSettled {
    let outcome = match result {
        Ok(WorkspaceRelocationResult::Completed { notice: None, .. }) => {
            WorkspaceRelocationTerminal::Completed
        }
        Ok(WorkspaceRelocationResult::Completed { .. }) => {
            WorkspaceRelocationTerminal::CleanupPending
        }
        Ok(WorkspaceRelocationResult::Cancelled { .. }) => WorkspaceRelocationTerminal::Cancelled,
        Err(_) => WorkspaceRelocationTerminal::Failed,
    };
    let busy = result
        .as_ref()
        .err()
        .is_some_and(WorkspaceRelocationError::is_busy);
    WorkspaceRelocationSettled { outcome, busy }
}

pub(super) struct ProgressReporter<'a> {
    events: &'a DesktopEvents,
    last: Option<(RelocationPhase, Instant)>,
}

impl<'a> ProgressReporter<'a> {
    pub(super) fn new(events: &'a DesktopEvents) -> Self {
        Self { events, last: None }
    }

    pub(super) fn report(&mut self, sample: RelocationProgress) {
        if self.last.is_some_and(|(phase, time)| {
            phase == sample.phase && time.elapsed() < PROGRESS_INTERVAL
        }) {
            return;
        }
        self.last = Some((sample.phase, Instant::now()));
        drop(self.events.publish(EventEnvelope::new(
            axlauncher_event::EventScope::System,
            EventOrigin::System,
            WorkspaceRelocationProgress::from(sample),
        )));
    }
}
