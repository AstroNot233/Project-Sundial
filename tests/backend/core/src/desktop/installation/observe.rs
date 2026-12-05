// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;
use std::num::NonZeroU8;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axlauncher_event::{
    BusConfig, CallbackError, CallbackOptions, DeliveryAttempt, EventBus, EventHandler, EventId,
    EventMetadata, HandlerOutcome, Registration, ScopedRegistration,
};
use axlauncher_install::prepare::Progress;
use uuid::Uuid;

use super::*;

#[derive(Default)]
struct History {
    deliveries: usize,
    applied: HashSet<EventId>,
    events: Vec<(InstallEvent, EventMetadata)>,
    terminals: Vec<(InstallTerminal, EventMetadata)>,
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

struct TerminalIdempotent(Arc<Mutex<History>>);

impl EventHandler<InstallTerminal> for TerminalIdempotent {
    async fn handle(
        &self,
        event: &EventEnvelope<InstallTerminal>,
        attempt: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        let mut history = self.0.lock().unwrap();
        history.deliveries += 1;
        if history.applied.insert(event.metadata().id) {
            history
                .terminals
                .push((event.payload().clone(), *event.metadata()));
        }
        if attempt.number == NonZeroU8::MIN {
            Err(CallbackError::Retryable)
        } else {
            Ok(HandlerOutcome::Continue)
        }
    }
}

fn handlers(
    bus: &EventBus,
    scope: EventScope,
    history: &Arc<Mutex<History>>,
) -> (ScopedRegistration, ScopedRegistration) {
    let options = CallbackOptions::new("test-install", 0, Duration::from_secs(5));
    let events = bus
        .register(
            scope,
            Registration::handler(options, Idempotent(Arc::clone(history))),
        )
        .unwrap();
    let terminals = bus
        .register(
            EventScope::System,
            Registration::handler(
                CallbackOptions::new("test-install-terminal", 0, Duration::from_secs(5)),
                TerminalIdempotent(Arc::clone(history)),
            ),
        )
        .unwrap();
    (events, terminals)
}

#[tokio::test]
async fn install_states_follow_the_worker_lifecycle_and_keep_one_terminal() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Installation(Uuid::new_v4());
    let history = Arc::new(Mutex::new(History::default()));
    let (_events, _terminals) = handlers(&bus, scope, &history);
    let terminal = events.try_reserve(EventScope::System).unwrap();
    let profile = InstanceId::from_profile(&Uuid::new_v4().to_string()).unwrap();
    let install = Observation::new(
        &events,
        scope,
        terminal,
        InstallPurpose::Profile,
        Some(profile),
        true,
    );
    drive_install(install);
    bus.shutdown().await;
    let history = history.lock().unwrap();
    assert_eq!(
        history
            .events
            .iter()
            .map(|(event, _)| event.state)
            .collect::<Vec<_>>(),
        [
            InstallState::Requested { retry: true },
            InstallState::Started,
            InstallState::Downloading {
                processed: 1,
                total: 100
            },
            InstallState::Downloading {
                processed: 100,
                total: 100
            },
            InstallState::Loader,
            InstallState::Processing,
            InstallState::Verifying,
            InstallState::Finalizing,
            InstallState::Retrying(InstallRetry::JavaProvisioned),
        ]
    );
    let cause = assert_terminal(&history, scope, profile);
    assert_eq!(
        history.applied.len(),
        history.events.len() + history.terminals.len()
    );
    assert_eq!(history.deliveries, 2 * (history.events.len() + 1));
    assert_chain(&history, scope, profile, cause);
}

fn drive_install(mut install: Observation<'_>) {
    install.started();
    let start = Progress::Downloading {
        processed: 1,
        total: 100,
    };
    burst_progress(&mut install, start);
    install.update(worker::Update::Progress(Progress::Loader), &mut |_| {});
    install.update(worker::Update::Progress(Progress::Java), &mut |_| {});
    install.update(
        worker::Update::Progress(Progress::CheckingFiles),
        &mut |_| {},
    );
    install.update(worker::Update::Progress(Progress::Finishing), &mut |_| {});
    install.update(worker::Update::RetryingAfterJava, &mut |_| {});
    install.finish(
        InstallOutcome::Ready,
        Some("fabric-loader-example".into()),
        None,
    );
}

fn assert_chain(history: &History, scope: EventScope, profile: InstanceId, cause: EventId) {
    for (event, metadata) in &history.events[1..] {
        assert_eq!(event.purpose, InstallPurpose::Profile);
        assert_eq!(event.instance, Some(profile));
        assert_eq!(metadata.scope, scope);
        assert_eq!(metadata.correlation_id, cause);
        assert_eq!(metadata.causation_id, Some(cause));
    }
}

fn assert_terminal(history: &History, scope: EventScope, profile: InstanceId) -> EventId {
    assert_eq!(history.terminals.len(), 1);
    let (terminal, metadata) = &history.terminals[0];
    assert_eq!(terminal.purpose(), InstallPurpose::Profile);
    assert_eq!(terminal.instance(), Some(profile));
    assert_eq!(terminal.outcome(), InstallOutcome::Ready);
    assert_eq!(terminal.version(), Some("fabric-loader-example"));
    assert_eq!(terminal.attempt(), scope);
    assert_eq!(metadata.scope, EventScope::System);
    let cause = history.events[0].1.id;
    assert_eq!(metadata.causation_id, Some(cause));
    cause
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
    let final_sample = Progress::Downloading {
        processed: 100,
        total: 100,
    };
    install.progress(final_sample, now);
    install.progress(final_sample, now + PROGRESS_INTERVAL);
}

#[tokio::test]
async fn a_dropped_attempt_still_reports_one_failed_terminal() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Installation(Uuid::new_v4());
    let history = Arc::new(Mutex::new(History::default()));
    let (_events, _terminals) = handlers(&bus, scope, &history);
    let terminal = events.try_reserve(EventScope::System).unwrap();
    let install = Observation::new(
        &events,
        scope,
        terminal,
        InstallPurpose::Profile,
        None,
        false,
    );
    drop(install);
    bus.shutdown().await;
    let history = history.lock().unwrap();
    assert_eq!(history.terminals.len(), 1);
    assert_eq!(history.terminals[0].0.outcome(), InstallOutcome::Failed);
    assert!(history.terminals[0].0.reason().is_some());
}

#[tokio::test]
async fn a_cancelled_attempt_keeps_its_own_outcome() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Installation(Uuid::new_v4());
    let history = Arc::new(Mutex::new(History::default()));
    let (_events, _terminals) = handlers(&bus, scope, &history);
    let terminal = events.try_reserve(EventScope::System).unwrap();
    let mut install = Observation::new(
        &events,
        scope,
        terminal,
        InstallPurpose::Profile,
        None,
        false,
    );
    install.update(worker::Update::Cancelled, &mut |_| {});
    install.finish(
        InstallOutcome::Canceled,
        None,
        Some("Installation cancelled.".into()),
    );
    bus.shutdown().await;
    let history = history.lock().unwrap();
    assert_eq!(history.terminals.len(), 1);
    assert_eq!(history.terminals[0].0.outcome(), InstallOutcome::Canceled);
}

#[tokio::test]
async fn reserved_install_terminal_survives_a_saturated_progress_queue() {
    use std::num::NonZeroUsize;

    let limit = NonZeroUsize::MIN;
    let scopes = NonZeroUsize::new(2).unwrap();
    let trace = NonZeroUsize::new(16).unwrap();
    let bus = EventBus::new(BusConfig::new(scopes, limit, trace, trace, NonZeroU8::MIN)).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Installation(Uuid::new_v4());
    let held = events.try_reserve(scope).unwrap();
    let terminal = events.try_reserve(EventScope::System).unwrap();
    let mut install = Observation::new(
        &events,
        scope,
        terminal,
        InstallPurpose::Profile,
        None,
        false,
    );
    install.progress(Progress::Finishing, Instant::now());
    bus.close();
    drop(held);
    install.finish(InstallOutcome::Ready, None, None);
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

#[test]
fn install_payloads_carry_no_session_credentials() {
    let terminal = InstallTerminal {
        attempt: EventScope::Installation(Uuid::new_v4()),
        purpose: InstallPurpose::Profile,
        instance: None,
        outcome: InstallOutcome::Ready,
        version: Some("fixture".into()),
        reason: None,
    };
    assert!(!format!("{terminal:?}").contains("accessToken"));
    assert!(!format!("{terminal:?}").contains("refreshToken"));
}
