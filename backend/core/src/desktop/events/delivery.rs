// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Publication of committed changes and the record of missed deliveries.

use axlauncher_event::{Delivery, EventEnvelope, EventMetadata, EventPayload, Reservation};
use axlauncher_observability::Metrics;

/// Publishes a committed change; a failure leaves a version gap, not a dead process.
///
/// Storage stays the source of truth. A subscriber that misses the event sees
/// the gap in the root's state version and rereads the stored state.
pub(in crate::desktop) fn publish_reserved<E: EventPayload>(
    reservation: Reservation,
    event: EventEnvelope<E>,
) -> Delivery {
    let metadata = *event.metadata();
    reservation
        .publish(event, interrupted)
        .unwrap_or_else(|error| {
            delivery_gap(&metadata, &error.to_string());
            Delivery::interrupted()
        })
}

pub(super) async fn publish_terminal<E: EventPayload>(
    slot: Reservation,
    cause: &EventMetadata,
    payload: E,
) {
    let event = slot.envelope(cause.origin, payload, Some(cause));
    if publish_reserved(slot, event).wait().await.is_err() {
        tracing::debug!(event_id = %cause.id.as_uuid(), "commit terminal was not delivered");
    }
}

fn interrupted(metadata: &EventMetadata) {
    delivery_gap(metadata, "dispatch was interrupted after commit");
}

/// Records a committed change whose event did not reach every subscriber.
pub(crate) fn delivery_gap(metadata: &EventMetadata, reason: &str) {
    Metrics::global()
        .counter(axlauncher_observability::metric::EVENT_DELIVERY_GAPS)
        .inc();
    tracing::error!(
        event_type = metadata.kind.payload_type,
        event_id = ?metadata.id,
        reason,
        "committed change was not delivered; views reread stored state"
    );
}

/// Stops the process when a finalizer breaks a programmer invariant, such as a
/// commit that panicked after it may have written.
pub fn fatal_delivery(metadata: &EventMetadata, reason: &str) -> ! {
    axlauncher_observability::fatal(&format!(
        "Fatal desktop event delivery failure for {} ({:?}): {reason}",
        metadata.kind.payload_type, metadata.id
    ));
    std::process::abort()
}
