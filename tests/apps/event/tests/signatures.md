
## Compile-time signature checks

An inventory handler must receive the registered event type.

```compile_fail,E0308
use axlauncher_event::{event_handler, CallbackError, CallbackOptions, DeliveryAttempt,
    EventCategory, EventEnvelope, EventPayload, HandlerOutcome, LifecyclePhase, ScopeFilter};
use std::num::NonZeroU16;
use std::time::Duration;

struct Example;
impl EventPayload for Example {
    const CATEGORY: EventCategory = EventCategory::Boot;
    const PHASE: LifecyclePhase = LifecyclePhase::Started;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

async fn handle(_: &EventEnvelope<()>, _: DeliveryAttempt) -> Result<HandlerOutcome, CallbackError> {
    Ok(HandlerOutcome::Continue)
}

event_handler!(Example, CallbackOptions::new("handle", 0, Duration::from_secs(1)),
    ScopeFilter::Any, handle);
```

A pre-hook must return a `PreOutcome` to express its decision.

```compile_fail,E0308
use axlauncher_event::{hook, CallbackError, CallbackOptions, EventCategory, EventEnvelope,
    EventPayload, HandlerOutcome, LifecyclePhase, ScopeFilter};
use std::num::NonZeroU16;
use std::time::Duration;

struct Example;
impl EventPayload for Example {
    const CATEGORY: EventCategory = EventCategory::Boot;
    const PHASE: LifecyclePhase = LifecyclePhase::Started;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

async fn hook_result(_: &EventEnvelope<Example>) -> Result<HandlerOutcome, CallbackError> {
    Ok(HandlerOutcome::StopPropagation)
}

hook!(pre, Example, CallbackOptions::new("gate", 0, Duration::from_secs(1)),
    ScopeFilter::Any, hook_result);
```
