use std::collections::HashSet;

use super::*;
use crate::{CallbackStage, EventDecision, EventId, FailureKind};

#[tokio::test]
async fn duplicate_window_keeps_pending_ids_and_evicts_old_completions() {
    let config = BusConfig::new(
        NonZeroUsize::MIN,
        NonZeroUsize::new(3).unwrap(),
        NonZeroUsize::new(16).unwrap(),
        NonZeroUsize::new(2).unwrap(),
        NonZeroU8::MIN,
    );
    let bus = EventBus::new(config).unwrap();
    let scope = EventScope::System;
    let original = event(scope, 1);
    let first = bus.try_publish(original.clone()).unwrap();
    assert_eq!(
        bus.try_publish(original.clone()).unwrap_err().reason(),
        PublishRejection::Duplicate
    );
    finish(first).await;
    finish(bus.try_publish(event(scope, 2)).unwrap()).await;
    assert_eq!(
        bus.try_publish(original.clone()).unwrap_err().reason(),
        PublishRejection::Duplicate
    );
    finish(bus.try_publish(event(scope, 3)).unwrap()).await;
    finish(bus.try_publish(original).unwrap()).await;
}

#[tokio::test]
async fn retry_keeps_identity_for_idempotent_effects_and_continues_after_errors() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let scope = EventScope::System;
    let effects = Arc::new(Mutex::new(HashSet::<EventId>::new()));
    let ledger = Arc::clone(&effects);
    let _retry = bus
        .register(
            scope,
            handler("retry", 10, move |event, attempt| {
                apply_once(&ledger, event.metadata().id, attempt)
            }),
        )
        .unwrap();
    let _bad = bus
        .register(
            scope,
            handler("permanent", 5, |_, _| Err(CallbackError::Permanent)),
        )
        .unwrap();
    let _after = bus
        .register(
            scope,
            handler("after", 0, |_, _| Ok(HandlerOutcome::Continue)),
        )
        .unwrap();

    let event = event(scope, 1);
    let id = event.metadata().id;
    let report = finish(bus.try_publish(event).unwrap()).await;
    assert_eq!(report.outcome.successful_handlers, 2);
    assert_eq!(report.outcome.failed_handlers, 1);
    assert_eq!(*effects.lock().unwrap(), HashSet::from([id]));
    let failures = callback_failures(&bus);
    assert_eq!(failures.len(), 2);
    assert_eq!(failures[0].kind, FailureKind::Retryable);
    assert!(failures[0].will_retry);
    assert_eq!(failures[1].kind, FailureKind::Permanent);
    assert!(!failures[1].will_retry);
}

fn apply_once(
    ledger: &Mutex<HashSet<EventId>>,
    id: EventId,
    attempt: DeliveryAttempt,
) -> Result<HandlerOutcome, CallbackError> {
    let applied = ledger.lock().unwrap().insert(id);
    assert_eq!(applied, attempt.number == NonZeroU8::MIN);
    if applied {
        Err(CallbackError::Retryable)
    } else {
        Ok(HandlerOutcome::Continue)
    }
}

struct Slow;

impl PreHook<Sample> for Slow {
    async fn before(&self, _: &EventEnvelope<Sample>) -> Result<PreOutcome, CallbackError> {
        std::future::pending().await
    }
}

impl EventHandler<Sample> for Slow {
    async fn handle(
        &self,
        _: &EventEnvelope<Sample>,
        _: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        std::future::pending().await
    }
}

impl PostHook<Sample> for Slow {
    async fn after(
        &self,
        _: &EventEnvelope<Sample>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        std::future::pending().await
    }
}

#[tokio::test(start_paused = true)]
async fn slow_hooks_time_out_once_and_allow_later_callbacks_to_run() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let scope = EventScope::System;
    let options = CallbackOptions::new("slow", 1, Duration::from_millis(1));
    let _pre = bus
        .register(scope, Registration::pre_hook::<Sample>(options, Slow))
        .unwrap();
    let _post = bus
        .register(scope, Registration::post_hook::<Sample>(options, Slow))
        .unwrap();
    let _handler = bus
        .register(
            scope,
            handler("handler", 0, |_, _| Ok(HandlerOutcome::Continue)),
        )
        .unwrap();
    let observed = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&observed);
    let _observer = bus
        .register(
            scope,
            post("observer", move |_| {
                count.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }),
        )
        .unwrap();

    let report = finish(bus.try_publish(event(scope, 1)).unwrap()).await;
    assert_eq!(report.outcome.successful_handlers, 1);
    assert_eq!(report.outcome.failed_pre_hooks, 1);
    assert_eq!(report.failed_post_hooks, 1);
    assert_eq!(observed.load(Ordering::Relaxed), 1);
    assert_eq!(
        callback_failures(&bus)
            .iter()
            .map(|failure| (
                failure.stage,
                failure.attempt.get(),
                failure.kind,
                failure.will_retry
            ))
            .collect::<Vec<_>>(),
        [
            (CallbackStage::Pre, 1, FailureKind::TimedOut, false),
            (CallbackStage::Post, 1, FailureKind::TimedOut, false),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn timed_out_handler_exhausts_attempts_without_stopping_propagation() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let scope = EventScope::System;
    let _slow = bus
        .register(
            scope,
            Registration::handler::<Sample>(
                CallbackOptions::new("slow", 1, Duration::from_millis(1)),
                Slow,
            ),
        )
        .unwrap();
    let _fast = bus
        .register(
            scope,
            handler("fast", 0, |_, _| Ok(HandlerOutcome::Continue)),
        )
        .unwrap();

    let report = finish(bus.try_publish(event(scope, 1)).unwrap()).await;
    assert_eq!(report.outcome.successful_handlers, 1);
    assert_eq!(report.outcome.failed_handlers, 1);
    assert_eq!(
        callback_failures(&bus)
            .into_iter()
            .map(|failure| (failure.attempt.get(), failure.kind, failure.will_retry))
            .collect::<Vec<_>>(),
        [
            (1, FailureKind::TimedOut, true),
            (2, FailureKind::TimedOut, true),
            (3, FailureKind::TimedOut, false),
        ]
    );
}

#[tokio::test]
async fn panics_and_hook_errors_are_isolated_by_stage() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let scope = EventScope::System;
    let _pre = bus
        .register(
            scope,
            pre("broken-gate", 0, || Err(CallbackError::Retryable)),
        )
        .unwrap();
    let _panic = bus
        .register(
            scope,
            handler("panic", 10, |_, _| panic!("fixture callback panic")),
        )
        .unwrap();
    let _next = bus
        .register(
            scope,
            handler("next", 0, |_, _| Ok(HandlerOutcome::Continue)),
        )
        .unwrap();
    let _post = bus
        .register(
            scope,
            post("broken-observer", |_| Err(CallbackError::Permanent)),
        )
        .unwrap();
    let observed = Arc::new(Mutex::new(None));
    let capture = Arc::clone(&observed);
    let _last = bus
        .register(
            scope,
            post("last", move |outcome| {
                *capture.lock().unwrap() = Some(outcome);
                Ok(())
            }),
        )
        .unwrap();

    let report = finish(bus.try_publish(event(scope, 1)).unwrap()).await;
    assert_eq!(report.outcome.decision, EventDecision::Allowed);
    assert_eq!(report.outcome.successful_handlers, 1);
    assert_eq!(report.outcome.failed_handlers, 1);
    assert_eq!(report.outcome.failed_pre_hooks, 1);
    assert_eq!(report.failed_post_hooks, 1);
    assert_eq!(*observed.lock().unwrap(), Some(report.outcome));
    assert_eq!(
        callback_failures(&bus)
            .into_iter()
            .map(|failure| (failure.stage, failure.kind, failure.will_retry))
            .collect::<Vec<_>>(),
        [
            (CallbackStage::Pre, FailureKind::Retryable, false),
            (CallbackStage::Handler, FailureKind::Panicked, false),
            (CallbackStage::Post, FailureKind::Permanent, false),
        ]
    );
    assert_eq!(
        finish(bus.try_publish(event(scope, 2)).unwrap()).await,
        report
    );
}

fn callback_failures(bus: &EventBus) -> Vec<crate::CallbackFailure> {
    bus.trace()
        .into_iter()
        .filter_map(|trace| match trace.outcome {
            TraceOutcome::CallbackFailed(failure) => Some(failure),
            _ => None,
        })
        .collect()
}

#[derive(Debug, Clone)]
struct RedactionFixture(&'static str);

impl EventPayload for RedactionFixture {
    const CATEGORY: EventCategory = EventCategory::Account;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

struct RejectFixture;

impl EventHandler<RedactionFixture> for RejectFixture {
    async fn handle(
        &self,
        event: &EventEnvelope<RedactionFixture>,
        _: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        assert!(!event.payload().0.is_empty());
        Err(CallbackError::Permanent)
    }
}

#[tokio::test]
async fn diagnostics_and_error_formatting_omit_payload_values() {
    const MARKER: &str = "sensitive-test-value";
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let scope = EventScope::System;
    let _handler = bus
        .register(
            scope,
            Registration::handler::<RedactionFixture>(options("reject", 0), RejectFixture),
        )
        .unwrap();
    let event = EventEnvelope::new(scope, EventOrigin::User, RedactionFixture(MARKER));
    assert!(!format!("{event:?}").contains(MARKER));
    let report = finish(bus.try_publish(event.clone()).unwrap()).await;
    assert_eq!(report.outcome.failed_handlers, 1);
    let duplicate = bus.try_publish(event).unwrap_err();
    assert!(!format!("{duplicate:?} {duplicate}").contains(MARKER));
    assert!(!format!("{:?}", bus.trace()).contains(MARKER));
}
