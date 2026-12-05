#[path = "bus/failures.rs"]
mod failures;
#[path = "bus/observability.rs"]
mod observability;
#[path = "bus/ordering.rs"]
mod ordering;
#[path = "bus/queues.rs"]
mod queues;
#[path = "bus/reservations.rs"]
mod reservations;

use std::num::NonZeroU16;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use uuid::Uuid;

use super::*;
use crate::{
    CallbackError, CallbackOptions, DeliveryAttempt, DispatchOutcome, EventCategory, EventHandler,
    EventOrigin, HandlerOutcome, LifecyclePhase, PostHook, PreHook, PreOutcome,
};

const DEADLINE: Duration = Duration::from_secs(5);

#[test]
fn starting_a_bus_requires_a_runtime() {
    assert!(matches!(
        EventBus::new(BusConfig::default()),
        Err(StartError::NoRuntime)
    ));
}

#[derive(Clone)]
struct Sample(usize);

impl EventPayload for Sample {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

fn event(scope: EventScope, number: usize) -> EventEnvelope<Sample> {
    EventEnvelope::new(scope, EventOrigin::User, Sample(number))
}

fn scope(number: u128) -> EventScope {
    EventScope::Instance(Uuid::from_u128(number))
}

async fn finish(receipt: Delivery) -> DispatchReport {
    tokio::time::timeout(DEADLINE, receipt.wait())
        .await
        .expect("bounded delivery")
        .expect("delivery report")
}

fn options(id: &'static str, priority: i16) -> CallbackOptions {
    CallbackOptions::new(id, priority, DEADLINE)
}

fn handler(
    id: &'static str,
    priority: i16,
    call: impl Fn(&EventEnvelope<Sample>, DeliveryAttempt) -> Result<HandlerOutcome, CallbackError>
    + Send
    + Sync
    + 'static,
) -> Registration {
    Registration::handler::<Sample>(options(id, priority), SyncHandler(call))
}

struct SyncHandler<F>(F);

impl<F> EventHandler<Sample> for SyncHandler<F>
where
    F: Fn(&EventEnvelope<Sample>, DeliveryAttempt) -> Result<HandlerOutcome, CallbackError>
        + Send
        + Sync
        + 'static,
{
    async fn handle(
        &self,
        event: &EventEnvelope<Sample>,
        attempt: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        (self.0)(event, attempt)
    }
}

fn pre(
    id: &'static str,
    priority: i16,
    call: impl Fn() -> Result<PreOutcome, CallbackError> + Send + Sync + 'static,
) -> Registration {
    Registration::pre_hook::<Sample>(options(id, priority), SyncPre(call))
}

struct SyncPre<F>(F);

impl<F> PreHook<Sample> for SyncPre<F>
where
    F: Fn() -> Result<PreOutcome, CallbackError> + Send + Sync + 'static,
{
    async fn before(&self, _: &EventEnvelope<Sample>) -> Result<PreOutcome, CallbackError> {
        (self.0)()
    }
}

fn post(
    id: &'static str,
    call: impl Fn(DispatchOutcome) -> Result<(), CallbackError> + Send + Sync + 'static,
) -> Registration {
    Registration::post_hook::<Sample>(options(id, 0), SyncPost(call))
}

struct SyncPost<F>(F);

impl<F> PostHook<Sample> for SyncPost<F>
where
    F: Fn(DispatchOutcome) -> Result<(), CallbackError> + Send + Sync + 'static,
{
    async fn after(
        &self,
        _: &EventEnvelope<Sample>,
        outcome: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        (self.0)(outcome)
    }
}

#[derive(Default)]
struct Gate {
    started: Notify,
    release: Notify,
    visits: AtomicUsize,
}

struct BlockFirst(Arc<Gate>);

impl EventHandler<Sample> for BlockFirst {
    async fn handle(
        &self,
        event: &EventEnvelope<Sample>,
        _: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        self.0.visits.fetch_add(1, Ordering::Relaxed);
        if event.payload().0 == 0 {
            self.0.started.notify_one();
            self.0.release.notified().await;
        }
        Ok(HandlerOutcome::Continue)
    }
}

fn register_gate(bus: &EventBus, scope: EventScope, gate: &Arc<Gate>) -> ScopedRegistration {
    bus.register(
        scope,
        Registration::handler::<Sample>(options("block", 10), BlockFirst(Arc::clone(gate))),
    )
    .unwrap()
}
