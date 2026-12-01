use std::num::NonZeroU16;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{
    BusConfig, BusObserver, CallbackObservation, CallbackObserver, CallbackStage, Delivery,
    DispatchReport, EventBus, EventCategory, EventEnvelope, EventHandler, EventMetadata,
    EventOrigin, EventPayload, EventScope, HandlerOutcome, LifecyclePhase, PublishRejection,
    QueueStats, Registration,
};
use crate::{CallbackError, CallbackOptions, DeliveryAttempt};

const DEADLINE: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct Sample;

impl EventPayload for Sample {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

struct Handler;

impl EventHandler<Sample> for Handler {
    async fn handle(
        &self,
        _: &EventEnvelope<Sample>,
        _: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        Ok(HandlerOutcome::Continue)
    }
}

#[derive(Default)]
struct BusRecorder {
    admitted: Mutex<Vec<EventMetadata>>,
    dispatched: Mutex<Vec<(EventMetadata, DispatchReport)>>,
    rejected: Mutex<Vec<(EventMetadata, PublishRejection)>>,
}

impl BusObserver for BusRecorder {
    fn admitted(&self, event: EventMetadata, _: QueueStats) {
        self.admitted.lock().unwrap().push(event);
    }

    fn rejected(&self, event: EventMetadata, reason: PublishRejection) {
        self.rejected.lock().unwrap().push((event, reason));
    }

    fn dispatched(&self, event: EventMetadata, report: DispatchReport, _: Duration) {
        self.dispatched.lock().unwrap().push((event, report));
    }
}

struct PanickingObserver;

impl BusObserver for PanickingObserver {
    fn admitted(&self, _: EventMetadata, _: QueueStats) {
        panic!("observer failure");
    }
}

#[derive(Default)]
struct CallbackRecorder {
    started: Mutex<Vec<(&'static str, CallbackStage)>>,
    finished: Mutex<Vec<(&'static str, CallbackStage, CallbackObservation)>>,
}

impl CallbackObserver for CallbackRecorder {
    fn started(&self, _: EventMetadata, stage: CallbackStage, callback: &'static str) {
        self.started.lock().unwrap().push((callback, stage));
    }

    fn finished(
        &self,
        _: EventMetadata,
        stage: CallbackStage,
        callback: &'static str,
        observation: CallbackObservation,
    ) {
        self.finished
            .lock()
            .unwrap()
            .push((callback, stage, observation));
    }
}

fn options(id: &'static str, priority: i16) -> CallbackOptions {
    CallbackOptions::new(id, priority, DEADLINE)
}

async fn wait(delivery: Delivery) -> DispatchReport {
    tokio::time::timeout(DEADLINE, delivery.wait())
        .await
        .expect("bounded delivery")
        .expect("delivery report")
}

#[tokio::test]
async fn bus_observers_see_admission_and_dispatch_with_trace_context() {
    let recorder = Arc::new(BusRecorder::default());
    let (bus, _diagnostics) =
        EventBus::with_diagnostics_and_observer(BusConfig::default(), Some(recorder.clone()))
            .unwrap();
    let _registration = bus
        .register(
            EventScope::System,
            Registration::handler::<Sample>(options("handler", 0), Handler),
        )
        .unwrap();
    let event = EventEnvelope::new(EventScope::System, EventOrigin::System, Sample);
    let metadata = *event.metadata();

    let report = wait(bus.try_publish(event).unwrap()).await;

    assert_eq!(report.outcome.successful_handlers, 1);
    assert_eq!(
        recorder.admitted.lock().unwrap().as_slice(),
        std::slice::from_ref(&metadata)
    );
    let dispatched = recorder.dispatched.lock().unwrap();
    assert_eq!(dispatched.len(), 1);
    assert_eq!(dispatched[0].0.trace.trace_id, metadata.trace.trace_id);
    assert_eq!(dispatched[0].0.trace.span_id, metadata.trace.span_id);
}

#[tokio::test]
async fn observer_panics_do_not_change_delivery() {
    let (bus, _diagnostics) = EventBus::with_diagnostics_and_observer(
        BusConfig::default(),
        Some(Arc::new(PanickingObserver)),
    )
    .unwrap();
    let _registration = bus
        .register(
            EventScope::System,
            Registration::handler::<Sample>(options("handler", 0), Handler),
        )
        .unwrap();

    let report = wait(
        bus.try_publish(EventEnvelope::new(
            EventScope::System,
            EventOrigin::System,
            Sample,
        ))
        .unwrap(),
    )
    .await;

    assert_eq!(report.outcome.successful_handlers, 1);
}

#[tokio::test]
async fn callback_observers_follow_priority_order_and_attempts() {
    let recorder = Arc::new(CallbackRecorder::default());
    let (bus, _diagnostics) =
        EventBus::with_diagnostics_and_observer(BusConfig::default(), None).unwrap();
    let _low = bus
        .register(
            EventScope::System,
            Registration::handler::<Sample>(options("low", 0), Handler)
                .with_observer(recorder.clone()),
        )
        .unwrap();
    let _high = bus
        .register(
            EventScope::System,
            Registration::handler::<Sample>(options("high", 10), Handler)
                .with_observer(recorder.clone()),
        )
        .unwrap();

    wait(
        bus.try_publish(EventEnvelope::new(
            EventScope::System,
            EventOrigin::System,
            Sample,
        ))
        .unwrap(),
    )
    .await;

    let started = recorder.started.lock().unwrap();
    assert_eq!(
        started.as_slice(),
        &[
            ("high", CallbackStage::Handler),
            ("low", CallbackStage::Handler)
        ]
    );
    let finished = recorder.finished.lock().unwrap();
    assert_eq!(finished.len(), 2);
    assert_eq!(finished[0].2.attempt.map(|attempt| attempt.get()), Some(1));
    assert!(finished[0].2.elapsed >= Duration::ZERO);
}
