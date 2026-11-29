// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;
use std::num::NonZeroU8;
use std::sync::{Arc, Mutex};

use axlauncher_event::{
    BusConfig, CallbackError, CallbackOptions, DeliveryAttempt, EventBus, EventHandler, EventId,
    HandlerOutcome, Registration,
};
use uuid::Uuid;

use super::*;

#[derive(Default)]
struct History {
    deliveries: usize,
    applied: HashSet<EventId>,
    events: Vec<(InstallEvent, EventMetadata)>,
}

struct Idempotent(Arc<Mutex<History>>);

impl EventHandler<InstallEvent> for Idempotent {
    async fn handle(
        &self,
        event: &EventEnvelope<InstallEvent>,
        attempt: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        let mut history = self.0.lock().unwrap();
        history.deliveries += 1;
        if history.applied.insert(event.metadata().id) {
            history.events.push((*event.payload(), *event.metadata()));
        }
        if attempt.number == NonZeroU8::MIN {
            Err(CallbackError::Retryable)
        } else {
            Ok(HandlerOutcome::Continue)
        }
    }
}

#[tokio::test]
async fn progress_is_throttled_and_retried_callbacks_keep_the_event_identity() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Installation(Uuid::new_v4());
    let history = Arc::new(Mutex::new(History::default()));
    let options = CallbackOptions::new("test-install", 0, Duration::from_secs(5));
    let _handler = bus
        .register(
            scope,
            Registration::handler(options, Idempotent(Arc::clone(&history))),
        )
        .unwrap();
    let profile = Uuid::new_v4();
    let mut install =
        Observation::new(&events, scope, InstallPurpose::Profile, Some(profile), true);
    install.started();
    let start = Progress::Downloading {
        processed: 1,
        total: 100,
    };
    burst_progress(&mut install, start);
    install.update(worker::Update::RetryingAfterJava, &mut |_| {});
    install.finish(events.try_reserve(scope).unwrap(), true);
    bus.shutdown().await;
    let history = history.lock().unwrap();
    assert_eq!(
        history
            .events
            .iter()
            .map(|(event, _)| event.state)
            .collect::<Vec<_>>(),
        [
            InstallState::Preparing,
            InstallState::Retrying(InstallRetry::Requested),
            InstallState::Started,
            InstallState::Progress(start),
            InstallState::Progress(Progress::Finishing),
            InstallState::Retrying(InstallRetry::JavaProvisioned),
            InstallState::Completed,
        ]
    );
    let cause = history.events[0].1.id;
    assert_eq!(history.applied.len(), history.events.len());
    assert_eq!(history.deliveries, 2 * history.events.len());
    for (event, metadata) in &history.events[1..] {
        assert_eq!(event.purpose, InstallPurpose::Profile);
        assert_eq!(event.profile, Some(profile));
        assert_eq!(metadata.scope, scope);
        assert_eq!(metadata.correlation_id, cause);
        assert_eq!(metadata.causation_id, Some(cause));
    }
}

fn burst_progress(install: &mut Observation<'_>, start: Progress) {
    let now = Instant::now();
    install.progress(start, now);
    for processed in 2..100 {
        install.progress(
            Progress::Downloading {
                processed,
                total: 100,
            },
            now,
        );
    }
    install.progress(start, now + PROGRESS_INTERVAL);
    install.progress(Progress::Finishing, now + PROGRESS_INTERVAL);
}

#[tokio::test]
async fn reserved_install_terminal_survives_a_saturated_progress_queue() {
    use std::num::NonZeroUsize;

    let limit = NonZeroUsize::MIN;
    let trace = NonZeroUsize::new(16).unwrap();
    let bus = EventBus::new(BusConfig::new(limit, limit, trace, trace, NonZeroU8::MIN)).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Installation(Uuid::new_v4());
    let terminal = events.try_reserve(scope).unwrap();
    let mut install = Observation::new(&events, scope, InstallPurpose::Profile, None, false);
    install.progress(Progress::Finishing, Instant::now());
    bus.close();
    install.finish(terminal, true);
    bus.shutdown().await;
    let trace = events.trace();
    assert!(trace.iter().any(|record| matches!(
        record.outcome,
        axlauncher_event::TraceOutcome::Rejected(axlauncher_event::PublishRejection::ScopeFull)
    )));
    assert_eq!(
        trace
            .iter()
            .filter(|record| matches!(
                record.outcome,
                axlauncher_event::TraceOutcome::Dispatched(_)
            ))
            .count(),
        1
    );
}
