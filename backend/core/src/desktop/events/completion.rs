// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! A reserved terminal event that settles a request with a private result.

use axlauncher_event::{EventId, EventOrigin, EventPayload, EventScope, Reservation, ReserveError};

use super::{DesktopEvents, publish_reserved};

/// The reserved terminal event for a desktop request with a private result.
pub struct RequestCompletion<E> {
    slot: Reservation,
    settled: E,
}

impl<E: EventPayload> RequestCompletion<E> {
    pub(in crate::desktop) fn reserve(
        events: &DesktopEvents,
        settled: E,
    ) -> Result<Self, ReserveError> {
        Ok(Self {
            slot: events.try_reserve(EventScope::System)?,
            settled,
        })
    }

    pub fn id(&self) -> EventId {
        self.slot.id()
    }

    pub async fn run<T>(self, request: impl Future<Output = T>) -> T {
        let result = request.await;
        let notice = self.slot.envelope(EventOrigin::System, self.settled, None);
        publish_reserved(self.slot, notice);
        result
    }
}
