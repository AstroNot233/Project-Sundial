use super::*;
use crate::{CallbackStage, EventDecision};

fn recording_handler(
    id: &'static str,
    priority: i16,
    outcome: HandlerOutcome,
    visits: &Arc<Mutex<Vec<(usize, &'static str)>>>,
) -> Registration {
    let visits = Arc::clone(visits);
    handler(id, priority, move |event, _| {
        visits.lock().unwrap().push((event.payload().0, id));
        Ok(outcome)
    })
}

#[tokio::test]
async fn fifo_dispatch_uses_priority_then_registration_order() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let scope = scope(1);
    let visits = Arc::new(Mutex::new(Vec::new()));
    let guards: Vec<_> = [("z-first", 1), ("a-second", 1), ("low", -1), ("high", 10)]
        .into_iter()
        .map(|(id, priority)| {
            bus.register(
                scope,
                recording_handler(id, priority, HandlerOutcome::Continue, &visits),
            )
            .unwrap()
        })
        .collect();

    let first = bus.try_publish(event(scope, 1)).unwrap();
    let second = bus.try_publish(event(scope, 2)).unwrap();
    assert_eq!(
        finish(first).await.outcome.successful_handlers,
        guards.len()
    );
    assert_eq!(
        finish(second).await.outcome.successful_handlers,
        guards.len()
    );
    assert_eq!(
        *visits.lock().unwrap(),
        [
            (1, "high"),
            (1, "z-first"),
            (1, "a-second"),
            (1, "low"),
            (2, "high"),
            (2, "z-first"),
            (2, "a-second"),
            (2, "low"),
        ]
    );
}

#[tokio::test]
async fn veto_and_cancel_skip_later_pre_hooks_and_handlers() {
    assert_gate_skips(PreOutcome::Veto, EventDecision::Vetoed).await;
    assert_gate_skips(PreOutcome::Cancel, EventDecision::Cancelled).await;
}

async fn assert_gate_skips(action: PreOutcome, decision: EventDecision) {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let scope = EventScope::System;
    let observations = Arc::new(Mutex::new(Vec::new()));
    let observer = Arc::clone(&observations);
    let _observer = bus
        .register(
            scope,
            post("observe", move |outcome| {
                observer.lock().unwrap().push(outcome);
                Ok(())
            }),
        )
        .unwrap();
    let _low = bus
        .register(scope, pre("late", 1, || Err(CallbackError::Permanent)))
        .unwrap();
    let _gate = bus
        .register(scope, pre("gate", 10, move || Ok(action)))
        .unwrap();
    let _handler = bus
        .register(
            scope,
            handler("handler", 100, |_, _| Ok(HandlerOutcome::Continue)),
        )
        .unwrap();

    let report = finish(bus.try_publish(event(scope, 1)).unwrap()).await;
    assert_eq!(report.outcome.decision, decision);
    assert_eq!(report.outcome.successful_handlers, 0);
    assert_eq!(report.outcome.failed_pre_hooks, 0);
    assert_eq!(*observations.lock().unwrap(), [report.outcome]);
}

#[tokio::test]
async fn stop_propagation_preserves_previous_effects_and_runs_post_hooks() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let scope = EventScope::System;
    let effects = Arc::new(Mutex::new(Vec::new()));
    let guards: Vec<_> = [
        ("skipped", -1, HandlerOutcome::Continue),
        ("first", 2, HandlerOutcome::Continue),
        ("stop", 1, HandlerOutcome::StopPropagation),
    ]
    .into_iter()
    .map(|(id, priority, outcome)| {
        bus.register(scope, recording_handler(id, priority, outcome, &effects))
            .unwrap()
    })
    .collect();
    let seen = Arc::new(Mutex::new(None));
    let observer = Arc::clone(&seen);
    let _post = bus
        .register(
            scope,
            post("observe", move |outcome| {
                *observer.lock().unwrap() = Some(outcome);
                Ok(())
            }),
        )
        .unwrap();

    let report = finish(bus.try_publish(event(scope, 1)).unwrap()).await;
    assert_eq!(guards.len(), 3);
    assert_eq!(*effects.lock().unwrap(), [(1, "first"), (1, "stop")]);
    assert_eq!(report.outcome.decision, EventDecision::Allowed);
    assert_eq!(report.outcome.stopped_by, Some("stop"));
    assert_eq!(report.outcome.successful_handlers, 2);
    assert_eq!(*seen.lock().unwrap(), Some(report.outcome));
}

#[tokio::test]
async fn duplicate_ids_are_local_to_overlapping_type_stage_and_scope() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let first = scope(1);
    let second = scope(2);
    let registration = || handler("shared", 1, |_, _| Ok(HandlerOutcome::Continue));
    let guard = bus.register(first, registration()).unwrap();
    let _other_scope = bus.register(second, registration()).unwrap();
    let _other_stage = bus
        .register(first, pre("shared", 1, || Ok(PreOutcome::Continue)))
        .unwrap();
    assert!(matches!(
        bus.register(first, registration()),
        Err(RegistrationError::Duplicate {
            id: "shared",
            stage: CallbackStage::Handler
        })
    ));
    drop(guard);
    assert_eq!(
        finish(bus.try_publish(event(first, 1)).unwrap())
            .await
            .outcome
            .successful_handlers,
        0
    );
    let _replacement = bus.register(first, registration()).unwrap();
    assert_eq!(
        finish(bus.try_publish(event(first, 2)).unwrap())
            .await
            .outcome
            .successful_handlers,
        1
    );
}
