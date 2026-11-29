use std::num::NonZeroU16;
use std::time::Duration;

use axlauncher_event::{
    BusConfig, CallbackError, CallbackOptions, CallbackStage, DeliveryAttempt, EventBus,
    EventCategory, EventEnvelope, EventPayload, EventScope, HandlerOutcome, LifecyclePhase,
    RegistrationError, ScopeFilter, StartError, event_handler,
};

struct Example;

impl EventPayload for Example {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Started;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

const OPTIONS: CallbackOptions = CallbackOptions::new("duplicate", 0, Duration::from_secs(1));

event_handler!(Example, OPTIONS, ScopeFilter::Any, observe);
event_handler!(
    Example,
    OPTIONS,
    ScopeFilter::Exact(EventScope::System),
    observe
);

async fn observe(
    _: &EventEnvelope<Example>,
    _: DeliveryAttempt,
) -> Result<HandlerOutcome, CallbackError> {
    Ok(HandlerOutcome::Continue)
}

#[tokio::test]
async fn overlapping_inventory_entries_reject_startup() {
    assert!(matches!(
        EventBus::new(BusConfig::default()),
        Err(StartError::Inventory(RegistrationError::Duplicate {
            id: "duplicate",
            stage: CallbackStage::Handler
        }))
    ));
}
