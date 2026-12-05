use super::*;

async fn started(gate: &Gate) {
    tokio::time::timeout(DEADLINE, gate.started.notified())
        .await
        .expect("gate should start");
}

#[tokio::test]
async fn blocked_scope_does_not_delay_or_observe_another_scope() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let first = scope(1);
    let second = scope(2);
    let gate = Arc::new(Gate::default());
    let _blocked = register_gate(&bus, first, &gate);
    let _second = bus
        .register(
            second,
            handler("isolated", 0, |_, _| Ok(HandlerOutcome::Continue)),
        )
        .unwrap();
    let active = bus.try_publish(event(first, 0)).unwrap();
    started(&gate).await;
    let queued = bus.try_publish(event(first, 1)).unwrap();
    let other = finish(bus.try_publish(event(second, 0)).unwrap()).await;
    assert_eq!(other.outcome.successful_handlers, 1);
    assert_eq!(gate.visits.load(Ordering::Relaxed), 1);
    gate.release.notify_one();
    assert_eq!(finish(active).await.outcome.successful_handlers, 1);
    assert_eq!(finish(queued).await.outcome.successful_handlers, 1);
}

#[tokio::test]
async fn runtime_removal_applies_to_the_next_dispatch_snapshot() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let scope = EventScope::System;
    let gate = Arc::new(Gate::default());
    let guard = register_gate(&bus, scope, &gate);
    let first = bus.try_publish(event(scope, 0)).unwrap();
    started(&gate).await;
    let second = bus.try_publish(event(scope, 1)).unwrap();
    drop(guard);
    gate.release.notify_one();
    assert_eq!(finish(first).await.outcome.successful_handlers, 1);
    assert_eq!(finish(second).await.outcome.successful_handlers, 0);
}

#[tokio::test]
async fn event_storm_bounds_queue_scope_count_trace_and_shutdown() {
    const QUEUE: NonZeroUsize = NonZeroUsize::new(4).unwrap();
    const TRACE: NonZeroUsize = NonZeroUsize::new(16).unwrap();
    const STORM: usize = 4_096;
    let config = BusConfig::new(NonZeroUsize::MIN, QUEUE, TRACE, TRACE, NonZeroU8::MIN);
    let bus = EventBus::new(config).unwrap();
    let busy = scope(1);
    let gate = Arc::new(Gate::default());
    let _gate = register_gate(&bus, busy, &gate);
    let active = bus.try_publish(event(busy, 0)).unwrap();
    started(&gate).await;
    let mut admitted: Vec<_> = (1..=QUEUE.get())
        .map(|number| bus.try_publish(event(busy, number)).unwrap())
        .collect();
    for number in QUEUE.get() + 1..=STORM {
        let rejected = bus.try_publish(event(busy, number)).unwrap_err();
        assert_eq!(rejected.reason(), PublishRejection::ScopeFull);
    }
    assert_eq!(admitted.len(), QUEUE.get());
    assert_eq!(bus.trace().len(), TRACE.get());
    assert!(
        bus.trace()
            .iter()
            .all(|trace| { trace.outcome == TraceOutcome::Rejected(PublishRejection::ScopeFull) })
    );
    let deferred = event(scope(2), 0);
    let id = deferred.metadata().id;
    let rejection = bus.try_publish(deferred).unwrap_err();
    assert_eq!(rejection.reason(), PublishRejection::ActiveScopesFull);
    assert_eq!(rejection.into_event().metadata().id, id);

    drop(admitted.pop());
    bus.close();
    assert_eq!(
        bus.try_publish(event(busy, 0)).unwrap_err().reason(),
        PublishRejection::Closed
    );
    gate.release.notify_one();
    tokio::time::timeout(DEADLINE, async {
        tokio::join!(bus.shutdown(), bus.shutdown())
    })
    .await
    .expect("all shutdown waiters should finish");
    finish(active).await;
    for delivery in admitted {
        finish(delivery).await;
    }
    assert_eq!(gate.visits.load(Ordering::Relaxed), QUEUE.get() + 1);
    assert_eq!(bus.trace().len(), TRACE.get());
}

#[tokio::test]
async fn retired_lanes_free_capacity_and_rejected_events_keep_their_identity() {
    let limit = NonZeroUsize::MIN;
    let config = BusConfig::new(limit, limit, limit, limit, NonZeroU8::MIN);
    let bus = EventBus::new(config).unwrap();
    let first = bus.try_publish(event(scope(1), 1)).unwrap();
    let rejection = bus.try_publish(event(scope(2), 1)).unwrap_err();
    assert_eq!(rejection.reason(), PublishRejection::ActiveScopesFull);
    let deferred = rejection.into_event();
    let id = deferred.metadata().id;
    finish(first).await;
    finish(bus.try_publish(deferred).unwrap()).await;
    assert_eq!(bus.trace()[0].event.id, id);
}

#[tokio::test]
async fn shutdown_admits_one_final_event_even_when_queues_are_full() {
    let limit = NonZeroUsize::MIN;
    for final_scope in [scope(1), EventScope::System] {
        let bus =
            EventBus::new(BusConfig::new(limit, limit, limit, limit, NonZeroU8::MIN)).unwrap();
        let busy = scope(1);
        let first = bus.try_publish(event(busy, 1)).unwrap();
        let final_event = bus.close_with(event(final_scope, 2)).unwrap();
        assert_eq!(
            bus.close_with(event(final_scope, 3)).unwrap_err().reason(),
            PublishRejection::Closed
        );
        bus.shutdown().await;
        finish(first).await;
        finish(final_event).await;
    }
}

#[tokio::test]
async fn live_diagnostics_keep_early_failures_and_count_their_own_overflow() {
    let limit = NonZeroUsize::MIN;
    let config = BusConfig::new(limit, limit, limit, limit, NonZeroU8::MIN);
    let (bus, mut diagnostics) = EventBus::with_diagnostics(config).unwrap();
    let handler = bus
        .register(
            scope(1),
            handler("fails", 0, |_, _| Err(CallbackError::Permanent)),
        )
        .unwrap();
    let first = event(scope(1), 1);
    let id = first.metadata().id;
    finish(bus.try_publish(first).unwrap()).await;
    finish(bus.try_publish(event(scope(1), 2)).unwrap()).await;
    drop(handler);
    finish(bus.try_publish(event(scope(1), 3)).unwrap()).await;
    assert!(bus.trace().iter().all(|record| record.event.id != id));

    bus.shutdown().await;
    let record = diagnostics.recv().await.unwrap();
    assert_eq!(record.event.id, id);
    assert!(matches!(record.outcome, TraceOutcome::CallbackFailed(_)));
    assert!(diagnostics.recv().await.is_none());
    assert_eq!(diagnostics.missed(), 1);
}

#[test]
fn runtime_shutdown_interrupts_active_and_queued_deliveries() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let bus = runtime.block_on(async { EventBus::new(BusConfig::default()).unwrap() });
    let scope = EventScope::System;
    let gate = Arc::new(Gate::default());
    let _gate = register_gate(&bus, scope, &gate);
    let active = bus.try_publish(event(scope, 0)).unwrap();
    runtime.block_on(started(&gate));
    let queued = bus.try_publish(event(scope, 1)).unwrap();
    let unstarted = bus.try_publish(event(self::scope(3), 0)).unwrap();
    drop(runtime);

    assert_eq!(
        futures::executor::block_on(active.wait()),
        Err(DeliveryInterrupted)
    );
    assert_eq!(
        futures::executor::block_on(queued.wait()),
        Err(DeliveryInterrupted)
    );
    assert_eq!(
        futures::executor::block_on(unstarted.wait()),
        Err(DeliveryInterrupted)
    );
    assert_eq!(
        bus.trace()
            .iter()
            .filter(|trace| trace.outcome == TraceOutcome::Interrupted)
            .count(),
        3
    );
    futures::executor::block_on(bus.shutdown());
}

#[tokio::test]
async fn reserved_terminal_delivery_survives_overload_and_shutdown() {
    let limit = NonZeroUsize::MIN;
    let bus = EventBus::new(BusConfig::new(limit, limit, limit, limit, NonZeroU8::MIN)).unwrap();
    let scope = EventScope::System;
    let slot = bus.reserve(scope, Duration::ZERO).unwrap();
    assert_eq!(
        bus.try_publish(event(scope, 1)).unwrap_err().reason(),
        PublishRejection::ScopeFull
    );
    assert!(matches!(
        bus.reserve(scope, Duration::ZERO),
        Err(ReserveError::TimedOut)
    ));
    bus.close();
    assert!(matches!(
        bus.reserve(scope, Duration::ZERO),
        Err(ReserveError::Closed)
    ));
    let terminal = slot.envelope(EventOrigin::System, event(scope, 2).payload().clone(), None);
    let id = terminal.metadata().id;
    let receipt = slot
        .publish(terminal, |_| panic!("the terminal was interrupted"))
        .unwrap();
    bus.shutdown().await;
    finish(receipt).await;
    assert_eq!(bus.trace()[0].event.id, id);
}
