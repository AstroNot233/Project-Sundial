// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Publishes host-owned embedded worker lifecycle observations.

use std::num::NonZeroU16;
use std::sync::{Arc, Mutex};

use axlauncher_event::{
    EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope, LifecyclePhase,
};
use axlauncher_worker::{
    LifecycleObserver, LifecycleSubscription, WorkerKind, WorkerLifecycle, WorkerState,
    subscribe_lifecycle,
};
use uuid::Uuid;

use super::DesktopEvents;

/// A typed lifecycle observation for one embedded worker slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerEvent {
    pub kind: WorkerKind,
    pub worker: u64,
    pub state: WorkerState,
}

impl EventPayload for WorkerEvent {
    const CATEGORY: EventCategory = EventCategory::Worker;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

impl WorkerEvent {
    pub const fn scope(self) -> EventScope {
        EventScope::Worker(Uuid::from_u64_pair(self.worker, self.kind.code()))
    }
}

pub(super) struct WorkerEvents {
    events: DesktopEvents,
    open: Mutex<bool>,
    subscription: Mutex<Option<LifecycleSubscription>>,
}

impl WorkerEvents {
    pub(super) fn install(events: DesktopEvents) -> Arc<Self> {
        let worker_events = Arc::new(Self {
            events,
            open: Mutex::new(true),
            subscription: Mutex::new(None),
        });
        let subscription = subscribe_lifecycle(worker_events.clone());
        *worker_events
            .subscription
            .lock()
            .expect("worker lifecycle subscription") = Some(subscription);
        worker_events
    }

    /// Stops intake before the desktop bus closes; later worker exits stay silent.
    pub(super) fn close(&self) {
        *self.open.lock().expect("worker lifecycle intake") = false;
        if let Some(mut subscription) = self
            .subscription
            .lock()
            .expect("worker lifecycle subscription")
            .take()
        {
            subscription.close();
        }
    }
}

impl LifecycleObserver for WorkerEvents {
    fn observe(&self, lifecycle: WorkerLifecycle) {
        if !*self.open.lock().expect("worker lifecycle intake") {
            return;
        }
        let event = WorkerEvent {
            kind: lifecycle.kind,
            worker: lifecycle.worker,
            state: lifecycle.state,
        };
        let envelope = EventEnvelope::new(event.scope(), EventOrigin::System, event);
        let _ = self.events.publish(envelope);
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/events/workers.rs"]
mod tests;
