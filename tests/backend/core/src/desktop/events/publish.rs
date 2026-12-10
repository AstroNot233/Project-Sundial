// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;

use axlauncher_event::{EventCategory, LifecyclePhase};
use axlauncher_observability::metric::EVENT_DELIVERY_GAPS;

use super::*;

#[derive(Clone)]
struct Marker;

impl EventPayload for Marker {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

#[test]
fn a_rejected_committed_publish_leaves_a_counted_gap_instead_of_aborting() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let events = lifecycle.events();
    let slot = events.try_reserve(EventScope::System).unwrap();
    let foreign = EventEnvelope::new(EventScope::System, EventOrigin::System, Marker);
    let gaps = Metrics::global().counter(EVENT_DELIVERY_GAPS);
    let before = gaps.get();
    let delivery = publish_reserved(slot, foreign);
    assert!(futures::executor::block_on(delivery.wait()).is_err());
    assert!(gaps.get() > before);
}
