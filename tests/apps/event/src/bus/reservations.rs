use super::*;

#[tokio::test]
async fn a_reserved_event_identity_is_routed_only_to_its_callback() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let lane = scope(11);
    let watched = bus.reserve(lane, Duration::ZERO).unwrap();
    let other = bus.reserve(lane, Duration::ZERO).unwrap();
    let visits = Arc::new(Mutex::new(Vec::new()));
    let _exact = bus
        .register_event(
            lane,
            watched.id(),
            recording_handler("exact", 0, HandlerOutcome::Continue, &visits),
        )
        .unwrap();

    let watched_event = watched.envelope(EventOrigin::System, Sample(7), None);
    let other_event = other.envelope(EventOrigin::System, Sample(8), None);
    let first = watched.publish(watched_event, |_| {}).ok().unwrap();
    let second = other.publish(other_event, |_| {}).ok().unwrap();

    assert_eq!(finish(first).await.outcome.successful_handlers, 1);
    assert_eq!(finish(second).await.outcome.successful_handlers, 0);
    assert_eq!(*visits.lock().unwrap(), [(7, "exact")]);
}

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
