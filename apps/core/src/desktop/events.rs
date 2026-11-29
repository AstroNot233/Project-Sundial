// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The desktop process's event context and lifecycle.

use axlauncher_event::{
    Delivery, EventBus, EventEnvelope, EventPayload, EventScope, Registration, RegistrationError,
    ScopedRegistration, TraceRecord,
};

mod lifecycle;

pub use lifecycle::{DesktopLifecycle, LifecycleEvent, Stage, StageStatus};

/// An application-owned event context shared by desktop services.
#[derive(Clone, Default)]
pub struct DesktopEvents(Option<EventBus>);

impl DesktopEvents {
    pub(super) fn with_bus(bus: EventBus) -> Self {
        Self(Some(bus))
    }

    /// Registers a callback in one exact scope. A disabled context has no registrations.
    pub fn register(
        &self,
        scope: EventScope,
        registration: Registration,
    ) -> Result<Option<ScopedRegistration>, RegistrationError> {
        self.0
            .as_ref()
            .map(|bus| bus.register(scope, registration))
            .transpose()
    }

    /// A snapshot of the current bounded dispatch diagnostics.
    pub fn trace(&self) -> Vec<TraceRecord> {
        self.0.as_ref().map_or_else(Vec::new, EventBus::trace)
    }

    pub(super) fn publish<E: EventPayload>(&self, event: EventEnvelope<E>) -> Option<Delivery> {
        self.0.as_ref()?.try_publish(event).ok()
    }
}
