use std::num::NonZeroU16;
use std::sync::Mutex;
use std::time::Duration;

use axlauncher_event::{
    BusConfig, CallbackError, CallbackOptions, CallbackStage, DeliveryAttempt, DispatchOutcome,
    EventBus, EventCategory, EventDecision, EventEnvelope, EventHandler, EventOrigin, EventPayload,
    EventScope, HandlerOutcome, LifecyclePhase, PreOutcome, Registration, RegistrationError,
    ScopeFilter, ScopeKind, event_handler, hook,
};
use uuid::Uuid;

struct Example(Mutex<Vec<&'static str>>);

impl EventPayload for Example {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Started;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

const SCOPES: ScopeFilter = ScopeFilter::Kind(ScopeKind::Instance);
const TIMEOUT: Duration = Duration::from_secs(5);

hook!(
    pre,
    Example,
    CallbackOptions::new("gate", 0, TIMEOUT),
    SCOPES,
    gate
);
event_handler!(
    Example,
    CallbackOptions::new("z-first", 5, TIMEOUT),
    SCOPES,
    first
);
event_handler!(
    Example,
    CallbackOptions::new("a-second", 5, TIMEOUT),
    SCOPES,
    second
);
hook!(
    post,
    Example,
    CallbackOptions::new("observer", 0, TIMEOUT),
    SCOPES,
    observe
);

async fn gate(event: &EventEnvelope<Example>) -> Result<PreOutcome, CallbackError> {
    event.payload().0.lock().unwrap().push("pre");
    Ok(PreOutcome::Continue)
}

async fn first(
    event: &EventEnvelope<Example>,
    _: DeliveryAttempt,
) -> Result<HandlerOutcome, CallbackError> {
    event.payload().0.lock().unwrap().push("first");
    Ok(HandlerOutcome::Continue)
}

async fn second(
    event: &EventEnvelope<Example>,
    _: DeliveryAttempt,
) -> Result<HandlerOutcome, CallbackError> {
    event.payload().0.lock().unwrap().push("second");
    Ok(HandlerOutcome::Continue)
}

async fn observe(
    event: &EventEnvelope<Example>,
    outcome: DispatchOutcome,
) -> Result<(), CallbackError> {
    assert_eq!(outcome.decision, EventDecision::Allowed);
    assert_eq!(outcome.successful_handlers, 3);
    assert_eq!(
        *event.payload().0.lock().unwrap(),
        ["pre", "first", "second", "runtime"]
    );
    Ok(())
}

struct RuntimeObserver;

impl EventHandler<Example> for RuntimeObserver {
    async fn handle(
        &self,
        event: &EventEnvelope<Example>,
        _: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        event.payload().0.lock().unwrap().push("runtime");
        Ok(HandlerOutcome::Continue)
    }
}

fn event(scope: EventScope) -> EventEnvelope<Example> {
    EventEnvelope::new(scope, EventOrigin::User, Example(Mutex::new(Vec::new())))
}

#[tokio::test]
async fn linked_inventory_dispatches_in_source_order_ahead_of_equal_runtime_priority() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let instance = EventScope::Instance(Uuid::from_u128(1));
    let _runtime = bus
        .register(
            instance,
            Registration::handler::<Example>(
                CallbackOptions::new("runtime", 5, TIMEOUT),
                RuntimeObserver,
            ),
        )
        .unwrap();
    let delivery = bus.try_publish(event(instance)).unwrap();
    let report = tokio::time::timeout(TIMEOUT, delivery.wait())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(report.outcome.successful_handlers, 3);
    assert_eq!(report.failed_post_hooks, 0);

    let outside = bus
        .try_publish(event(EventScope::Root(Uuid::from_u128(1))))
        .unwrap();
    let report = tokio::time::timeout(TIMEOUT, outside.wait())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(report.outcome.successful_handlers, 0);
    assert_eq!(report.failed_post_hooks, 0);
}

#[tokio::test]
async fn an_exact_runtime_registration_conflicts_with_overlapping_inventory_only() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let registration = || {
        Registration::handler::<Example>(
            CallbackOptions::new("z-first", 9, TIMEOUT),
            RuntimeObserver,
        )
    };
    let instance = EventScope::Instance(Uuid::from_u128(1));
    assert!(matches!(
        bus.register(instance, registration()),
        Err(RegistrationError::Duplicate {
            id: "z-first",
            stage: CallbackStage::Handler
        })
    ));
    let _outside = bus.register(EventScope::System, registration()).unwrap();
}
