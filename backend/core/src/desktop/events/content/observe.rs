// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;

use axlauncher_event::{
    Delivery, EventBus, EventCategory, EventEnvelope, EventId, EventOrigin, EventPayload,
    EventScope, LifecyclePhase, Reservation,
};

use super::{ContentFailure, RemoteCoverage};
use crate::desktop::events::publish_reserved;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentStage {
    Queued,
    Scanning,
    Hashing,
    Resolving,
    Finishing,
}

/// A sample scoped to the instance directory and correlated to its terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentRefreshEvent {
    pub terminal: EventId,
    pub stage: ContentStage,
    pub files: usize,
    pub hashed: usize,
    pub resolved: usize,
    pub revision: u64,
}

/// Prompts open instance views to reread metadata after a maintenance batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentMaintenanceCompleted(pub(super) u64);

/// Invalidates destination reads after a content operation changes local files.
#[derive(Clone, Copy)]
pub struct ContentInventoryChanged;

impl EventPayload for ContentInventoryChanged {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl ContentMaintenanceCompleted {
    pub fn revision(&self) -> u64 {
        self.0
    }
}

impl EventPayload for ContentMaintenanceCompleted {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshOutcome {
    Completed(RemoteCoverage),
    Canceled,
    Failed(ContentFailure),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshKind {
    Instance,
    Project,
}

/// One reliable terminal in the system lane for an admitted content refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentRefreshTerminal {
    pub subject: EventScope,
    pub kind: RefreshKind,
    pub outcome: RefreshOutcome,
    pub revision: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentOperationKind {
    Install,
    Remove,
    Switch,
    Upgrade,
    SetEnabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationOutcome {
    Completed { succeeded: usize, failed: usize },
    Canceled,
    Failed(ContentFailure),
}

/// One reliable terminal for a batch of content mutations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentOperationTerminal {
    pub subject: EventScope,
    pub kind: ContentOperationKind,
    pub outcome: OperationOutcome,
    pub revision: u64,
}

impl EventPayload for ContentOperationTerminal {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl EventPayload for ContentRefreshEvent {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Progress;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl EventPayload for ContentRefreshTerminal {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

pub(super) struct ContentObservation {
    bus: EventBus,
    scope: EventScope,
    terminal: Option<Reservation>,
    last_progress: Option<Delivery>,
    revision: u64,
    kind: RefreshKind,
}

impl ContentObservation {
    pub(super) fn new(bus: EventBus, scope: EventScope, terminal: Reservation) -> Self {
        Self {
            bus,
            scope,
            terminal: Some(terminal),
            last_progress: None,
            revision: 0,
            kind: RefreshKind::Instance,
        }
    }

    pub(super) fn project(bus: EventBus, scope: EventScope, slot: Reservation) -> Self {
        let mut observe = Self::new(bus, scope, slot);
        observe.kind = RefreshKind::Project;
        observe
    }

    pub(super) fn progress(
        &mut self,
        stage: ContentStage,
        revision: u64,
        files: usize,
        hashed: usize,
        resolved: usize,
    ) {
        self.revision = revision;
        let terminal = self
            .terminal
            .as_ref()
            .expect("active content observation")
            .id();
        let event = EventEnvelope::new(
            self.scope,
            EventOrigin::System,
            ContentRefreshEvent {
                terminal,
                stage,
                files,
                hashed,
                resolved,
                revision,
            },
        );
        if let Ok(delivery) = self.bus.try_publish(event) {
            self.last_progress = Some(delivery);
        }
    }

    pub(super) async fn settle_progress(&mut self) {
        if let Some(delivery) = self.last_progress.take()
            && let Err(error) = delivery.wait().await
        {
            tracing::debug!(%error, "content refresh progress delivery was interrupted");
        }
    }

    pub(super) fn finish(&mut self, outcome: RefreshOutcome) {
        let Some(slot) = self.terminal.take() else {
            return;
        };
        let terminal = ContentRefreshTerminal {
            subject: self.scope,
            kind: self.kind,
            outcome,
            revision: self.revision,
        };
        let event = slot.envelope(EventOrigin::System, terminal, None);
        publish_reserved(slot, event);
    }
}

impl Drop for ContentObservation {
    fn drop(&mut self) {
        self.finish(RefreshOutcome::Failed(ContentFailure::EndedWithoutOutcome));
    }
}
