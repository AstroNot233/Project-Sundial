// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashSet;
use std::num::NonZeroU8;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axlauncher_event::{
    BusConfig, CallbackError, CallbackOptions, DeliveryAttempt, DispatchOutcome, EventBus,
    EventEnvelope, EventHandler, HandlerOutcome, PostHook, Registration, ScopedRegistration,
};
use uuid::Uuid;

use super::*;

#[derive(Default)]
struct History {
    deliveries: usize,
    applied: HashSet<EventId>,
    states: Vec<LaunchState>,
    terminals: Vec<LaunchTerminal>,
}

struct StateHandler(Arc<Mutex<History>>);

impl EventHandler<LaunchEvent> for StateHandler {
    async fn handle(
        &self,
        event: &EventEnvelope<LaunchEvent>,
        attempt: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        let mut history = self.0.lock().unwrap();
        history.deliveries += 1;
        if history.applied.insert(event.metadata().id) {
            history.states.push(event.payload().state);
        }
        retry(attempt)
    }
}

struct TerminalHandler(Arc<Mutex<History>>);

impl EventHandler<LaunchTerminal> for TerminalHandler {
    async fn handle(
        &self,
        event: &EventEnvelope<LaunchTerminal>,
        attempt: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        let mut history = self.0.lock().unwrap();
        history.deliveries += 1;
        if history.applied.insert(event.metadata().id) {
            history.terminals.push(event.payload().clone());
        }
        retry(attempt)
    }
}

fn retry(attempt: DeliveryAttempt) -> Result<HandlerOutcome, CallbackError> {
    if attempt.number == NonZeroU8::MIN {
        Err(CallbackError::Retryable)
    } else {
        Ok(HandlerOutcome::Continue)
    }
}

fn handlers(
    bus: &EventBus,
    scope: EventScope,
    history: &Arc<Mutex<History>>,
) -> (ScopedRegistration, ScopedRegistration) {
    let events = bus
        .register(
            scope,
            Registration::handler(
                CallbackOptions::new("launch-states", 0, Duration::from_secs(5)),
                StateHandler(Arc::clone(history)),
            ),
        )
        .unwrap();
    let terminal = bus
        .register(
            EventScope::System,
            Registration::handler(
                CallbackOptions::new("launch-terminal", 0, Duration::from_secs(5)),
                TerminalHandler(Arc::clone(history)),
            ),
        )
        .unwrap();
    (events, terminal)
}

#[tokio::test]
async fn launch_states_follow_the_process_and_terminal_stays_unique() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Launch(Uuid::new_v4());
    let history = Arc::new(Mutex::new(History::default()));
    let (_states, _terminal) = handlers(&bus, scope, &history);
    let terminal = events.try_reserve(EventScope::System).unwrap();
    let mut attempt = Observation::new(&events, scope, terminal);
    attempt.advance(LaunchState::Prepared);
    attempt.advance(LaunchState::Starting);
    let started = attempt.game_notice();
    started(None);
    attempt.finish(LaunchOutcome::Exited, None);
    bus.shutdown().await;
    let history = history.lock().unwrap();
    assert_eq!(
        history.states,
        [
            LaunchState::Requested,
            LaunchState::Prepared,
            LaunchState::Starting,
            LaunchState::Running,
        ]
    );
    assert_eq!(history.terminals.len(), 1);
    assert_eq!(history.terminals[0].outcome(), LaunchOutcome::Exited);
    assert_eq!(history.terminals[0].attempt(), scope);
    assert_eq!(
        history.applied.len(),
        history.states.len() + history.terminals.len()
    );
    assert_eq!(history.deliveries, 2 * (history.states.len() + 1));
}

#[tokio::test]
async fn a_late_running_notice_cannot_follow_the_terminal() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Launch(Uuid::new_v4());
    let history = Arc::new(Mutex::new(History::default()));
    let (_states, _terminal) = handlers(&bus, scope, &history);
    let terminal = events.try_reserve(EventScope::System).unwrap();
    let attempt = Observation::new(&events, scope, terminal);
    let late = attempt.game_notice();
    attempt.finish(
        LaunchOutcome::Failed(LaunchFailureKind::Other),
        Some("start failure".into()),
    );
    late(None);
    bus.shutdown().await;
    let history = history.lock().unwrap();
    assert!(!history.states.contains(&LaunchState::Running));
    assert_eq!(
        history.terminals[0].outcome(),
        LaunchOutcome::Failed(LaunchFailureKind::Other)
    );
    assert_eq!(history.terminals[0].reason(), Some("start failure"));
}

#[tokio::test]
async fn a_dropped_launch_reports_one_failed_terminal() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Launch(Uuid::new_v4());
    let history = Arc::new(Mutex::new(History::default()));
    let (_states, _terminal) = handlers(&bus, scope, &history);
    let terminal = events.try_reserve(EventScope::System).unwrap();
    drop(Observation::new(&events, scope, terminal));
    bus.shutdown().await;
    let history = history.lock().unwrap();
    assert_eq!(history.terminals.len(), 1);
    assert_eq!(
        history.terminals[0].outcome(),
        LaunchOutcome::Failed(LaunchFailureKind::Other)
    );
}

#[tokio::test]
async fn a_cancelled_launch_has_one_cancelled_terminal() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Launch(Uuid::new_v4());
    let history = Arc::new(Mutex::new(History::default()));
    let (_states, _terminal) = handlers(&bus, scope, &history);
    let terminal = events.try_reserve(EventScope::System).unwrap();
    Observation::new(&events, scope, terminal).finish(LaunchOutcome::Canceled, None);
    bus.shutdown().await;
    let history = history.lock().unwrap();
    assert_eq!(history.terminals.len(), 1);
    assert_eq!(history.terminals[0].outcome(), LaunchOutcome::Canceled);
}

#[tokio::test]
async fn a_committed_terminal_is_delivered_after_admission_closes() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Launch(Uuid::new_v4());
    let history = Arc::new(Mutex::new(History::default()));
    let (_states, _terminal) = handlers(&bus, scope, &history);
    let terminal = events.try_reserve(EventScope::System).unwrap();
    let attempt = Observation::new(&events, scope, terminal);
    bus.close();
    attempt.finish(LaunchOutcome::Exited, None);
    bus.shutdown().await;
    let history = history.lock().unwrap();
    assert_eq!(history.terminals.len(), 1);
}

#[test]
fn launch_payloads_carry_no_session_credentials() {
    let terminal = LaunchTerminal {
        attempt: EventScope::Launch(Uuid::new_v4()),
        outcome: LaunchOutcome::Exited,
        reason: None,
        exit: None,
        has_report: false,
        installed_version: None,
    };
    assert!(!format!("{terminal:?}").contains("accessToken"));
    assert!(!format!("{terminal:?}").contains("session"));
}

struct SlowRunning(Arc<Mutex<Vec<&'static str>>>);

impl PostHook<LaunchEvent> for SlowRunning {
    async fn after(
        &self,
        event: &EventEnvelope<LaunchEvent>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        record_running(&self.0, event.payload().state).await;
        Ok(())
    }
}

async fn record_running(order: &Mutex<Vec<&'static str>>, state: LaunchState) {
    if state == LaunchState::Running {
        tokio::time::sleep(Duration::from_millis(50)).await;
        order.lock().unwrap().push("running");
    }
}

struct SlowTerminal(Arc<Mutex<Vec<&'static str>>>);

impl PostHook<LaunchTerminal> for SlowTerminal {
    async fn after(
        &self,
        _: &EventEnvelope<LaunchTerminal>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.lock().unwrap().push("terminal");
        Ok(())
    }
}

#[tokio::test]
async fn terminal_waits_for_the_running_transition_to_dispatch() {
    let bus = EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let scope = EventScope::Launch(Uuid::new_v4());
    let order = Arc::new(Mutex::new(Vec::new()));

    let _running = events
        .register(
            scope,
            Registration::post_hook(
                CallbackOptions::new("slow-launch-running", 0, Duration::from_secs(5)),
                SlowRunning(Arc::clone(&order)),
            ),
        )
        .unwrap();
    let _terminal = events
        .register(
            EventScope::System,
            Registration::post_hook(
                CallbackOptions::new("slow-launch-terminal", 0, Duration::from_secs(5)),
                SlowTerminal(Arc::clone(&order)),
            ),
        )
        .unwrap();
    let terminal = events.try_reserve(EventScope::System).unwrap();
    let mut attempt = Observation::new(&events, scope, terminal);
    attempt.advance(LaunchState::Prepared);
    attempt.advance(LaunchState::Starting);
    attempt.game_notice()(None);
    attempt
        .finish_after_dispatch(LaunchOutcome::Exited, None)
        .await;
    bus.shutdown().await;
    assert_eq!(*order.lock().unwrap(), ["running", "terminal"]);
}
