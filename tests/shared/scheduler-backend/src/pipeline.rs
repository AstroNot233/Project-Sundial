// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::{BackendScheduler, Limits};
use axlauncher_event::{
    BusConfig, CallbackError, DispatchOutcome, EventBus, EventCategory, EventEnvelope, EventOrigin,
    EventPayload, EventScope, LifecyclePhase, PostHook, Registration, ReserveError,
};
use axlauncher_scheduler::{CallbackOptions, HandlerOutcome, Reply, SchedulerError};

#[path = "pipeline/cancellation.rs"]
mod cancellation;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Sample(u8);

impl EventPayload for Sample {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Failure {
    Command,
    ReservationRejected,
}

impl From<SchedulerError> for Failure {
    fn from(_: SchedulerError) -> Self {
        Self::Command
    }
}

impl Command for Sample {
    type Progress = ();
    type Prepared = u8;
    type Output = u8;
    type Error = Failure;
}

struct Ordered {
    priority: i16,
    stop: bool,
    seen: Arc<Mutex<Vec<i16>>>,
}

impl Handler<Sample> for Ordered {
    fn handle<'work>(
        &'work self,
        _: &'work EventEnvelope<Sample>,
        _: CommandContext<()>,
        prepared: &'work mut Option<u8>,
    ) -> futures::future::BoxFuture<'work, Result<HandlerOutcome, Failure>> {
        *prepared = Some(self.priority as u8);
        self.seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(self.priority);
        let decision = if self.stop {
            HandlerOutcome::StopPropagation
        } else {
            HandlerOutcome::Continue
        };
        Box::pin(async move { Ok(decision) })
    }
}

struct Failing;

impl Handler<Sample> for Failing {
    fn handle<'work>(
        &'work self,
        _: &'work EventEnvelope<Sample>,
        _: CommandContext<()>,
        _: &'work mut Option<u8>,
    ) -> futures::future::BoxFuture<'work, Result<HandlerOutcome, Failure>> {
        Box::pin(async { Err(Failure::Command) })
    }
}

struct Slow;

impl Handler<Sample> for Slow {
    fn handle<'work>(
        &'work self,
        _: &'work EventEnvelope<Sample>,
        _: CommandContext<()>,
        _: &'work mut Option<u8>,
    ) -> futures::future::BoxFuture<'work, Result<HandlerOutcome, Failure>> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            Ok(HandlerOutcome::Continue)
        })
    }
}

struct Panics;

impl Handler<Sample> for Panics {
    fn handle<'work>(
        &'work self,
        _: &'work EventEnvelope<Sample>,
        _: CommandContext<()>,
        _: &'work mut Option<u8>,
    ) -> futures::future::BoxFuture<'work, Result<HandlerOutcome, Failure>> {
        Box::pin(async { panic!("handler panic") })
    }
}

struct Gate(Arc<tokio::sync::Notify>);

impl PostHook<Sample> for Gate {
    async fn after(
        &self,
        _: &EventEnvelope<Sample>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.notified().await;
        Ok(())
    }
}

struct Recording {
    bus: EventBus,
    reserved: Mutex<usize>,
    committed: Mutex<usize>,
    published: Mutex<usize>,
    observed: Mutex<usize>,
    commit_gate: Option<(tokio::sync::Notify, tokio::sync::Notify)>,
}

impl Recording {
    fn new() -> Arc<Self> {
        Self::with_gate(None)
    }

    fn with_gate(commit_gate: Option<(tokio::sync::Notify, tokio::sync::Notify)>) -> Arc<Self> {
        Arc::new(Self {
            bus: EventBus::new(BusConfig::default()).unwrap(),
            reserved: Mutex::new(0),
            committed: Mutex::new(0),
            published: Mutex::new(0),
            observed: Mutex::new(0),
            commit_gate,
        })
    }

    fn count(counter: &Mutex<usize>) -> usize {
        *counter
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn wait_before_commit(&self, prepared: u8) -> Result<u8, Failure> {
        if let Some((started, release)) = &self.commit_gate {
            started.notify_one();
            release.notified().await;
        }
        Ok(prepared)
    }
}

impl Finalizer<Sample> for Arc<Recording> {
    type Slots = axlauncher_event::Reservation;
    type Committed = u8;

    fn reserve(&self, command: &EventEnvelope<Sample>) -> Result<Self::Slots, Failure> {
        *self
            .reserved
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
        self.bus
            .reserve(command.metadata().scope, Duration::ZERO)
            .map_err(|error| match error {
                ReserveError::Closed => Failure::ReservationRejected,
                ReserveError::TimedOut => SchedulerError::Busy.into(),
            })
    }

    fn commit(
        &self,
        _: &EventEnvelope<Sample>,
        prepared: u8,
    ) -> futures::future::BoxFuture<'_, Result<u8, Failure>> {
        *self
            .committed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
        Box::pin(self.wait_before_commit(prepared))
    }

    fn publish(
        &self,
        slot: Self::Slots,
        command: &EventEnvelope<Sample>,
        outcome: Result<u8, Failure>,
    ) -> (axlauncher_event::Delivery, Result<u8, Failure>) {
        *self
            .published
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
        let event = slot.envelope(
            EventOrigin::User,
            Sample(command.payload().0),
            Some(command.metadata()),
        );
        let delivery = slot
            .publish(event, |_| panic!("test bus interrupted"))
            .unwrap_or_else(|error| panic!("test publication failed: {error}"));
        (delivery, outcome)
    }

    fn observe(&self, _: DispatchObservation) {
        *self
            .observed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
    }

    fn diverged(&self, _: &axlauncher_event::EventMetadata, reason: &str) -> ! {
        panic!("{reason}")
    }
}

fn backend() -> BackendScheduler {
    BackendScheduler::new(tokio::runtime::Handle::current(), Limits::default())
}

#[tokio::test]
async fn priority_order_stop_and_one_commit() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recording = Recording::new();
    let backend = backend();
    let pipeline = Pipeline::builder(&backend, Arc::clone(&recording))
        .handler(
            CallbackOptions::new("low", 1, Duration::from_secs(1)),
            Ordered {
                priority: 1,
                stop: false,
                seen: Arc::clone(&seen),
            },
        )
        .handler(
            CallbackOptions::new("high", 9, Duration::from_secs(1)),
            Ordered {
                priority: 9,
                stop: true,
                seen: Arc::clone(&seen),
            },
        )
        .handler(
            CallbackOptions::new("never", 0, Duration::from_secs(1)),
            Ordered {
                priority: 0,
                stop: false,
                seen: Arc::clone(&seen),
            },
        )
        .build();
    let command = EventEnvelope::new(EventScope::System, EventOrigin::User, Sample(0));
    let reply: Reply<u8, Failure> = pipeline.submit(command);
    assert_eq!(reply.await, Ok(9));
    assert_eq!(
        *seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        [9]
    );
    assert_eq!(Recording::count(&recording.reserved), 1);
    assert_eq!(Recording::count(&recording.committed), 1);
    assert_eq!(Recording::count(&recording.published), 1);
    assert_eq!(Recording::count(&recording.observed), 1);
}

#[tokio::test]
async fn the_reply_resolves_after_the_terminal_is_delivered() {
    let recording = Recording::new();
    let release = Arc::new(tokio::sync::Notify::new());
    let _registration = recording
        .bus
        .register(
            EventScope::System,
            Registration::post_hook(
                CallbackOptions::new("gate", 0, Duration::from_secs(1)),
                Gate(Arc::clone(&release)),
            ),
        )
        .unwrap();
    let backend = backend();
    let pipeline = Pipeline::builder(&backend, Arc::clone(&recording))
        .handler(
            CallbackOptions::new("handler", 0, Duration::from_secs(1)),
            Ordered {
                priority: 0,
                stop: false,
                seen: Arc::new(Mutex::new(Vec::new())),
            },
        )
        .build();
    let command = EventEnvelope::new(EventScope::System, EventOrigin::User, Sample(2));
    let task = tokio::spawn(async move { pipeline.submit(command).await });
    tokio::time::sleep(Duration::from_millis(25)).await;
    assert!(
        !task.is_finished(),
        "the reply must wait for the terminal delivery"
    );
    release.notify_one();
    assert_eq!(task.await.unwrap(), Ok(0));
}

#[tokio::test]
async fn a_handler_error_publishes_one_failure_terminal_without_a_commit() {
    let recording = Recording::new();
    let backend = backend();
    let pipeline = Pipeline::builder(&backend, Arc::clone(&recording))
        .handler(
            CallbackOptions::new("failure", 0, Duration::from_secs(1)),
            Failing,
        )
        .build();
    let command = EventEnvelope::new(EventScope::System, EventOrigin::User, Sample(3));
    assert_eq!(pipeline.submit(command).await, Err(Failure::Command));
    assert_eq!(Recording::count(&recording.reserved), 1);
    assert_eq!(Recording::count(&recording.committed), 0);
    assert_eq!(Recording::count(&recording.published), 1);
}

#[tokio::test]
async fn an_unhandled_chain_still_publishes_one_terminal() {
    let recording = Recording::new();
    let backend = backend();
    let pipeline = Pipeline::builder(&backend, Arc::clone(&recording)).build();
    let command = EventEnvelope::new(EventScope::System, EventOrigin::User, Sample(4));
    assert_eq!(pipeline.submit(command).await, Err(Failure::Command));
    assert_eq!(Recording::count(&recording.committed), 0);
    assert_eq!(Recording::count(&recording.published), 1);
}

#[tokio::test]
async fn a_handler_deadline_or_panic_becomes_one_failure_terminal() {
    assert_handler_failure(Slow).await;
    assert_handler_failure(Panics).await;
}

async fn assert_handler_failure(handler: impl Handler<Sample>) {
    let recording = Recording::new();
    let backend = backend();
    let options = CallbackOptions::new("bounded", 0, Duration::from_millis(5));
    let pipeline = Pipeline::builder(&backend, Arc::clone(&recording))
        .handler(options, handler)
        .build();
    let command = EventEnvelope::new(EventScope::System, EventOrigin::User, Sample(6));
    assert_eq!(pipeline.submit(command).await, Err(Failure::Command));
    assert_eq!(Recording::count(&recording.committed), 0);
    assert_eq!(Recording::count(&recording.published), 1);
}

#[tokio::test]
async fn a_rejected_reservation_runs_no_handler_and_publishes_nothing() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recording = Recording::new();
    recording.bus.close();
    let backend = backend();
    let pipeline = Pipeline::builder(&backend, Arc::clone(&recording))
        .handler(
            CallbackOptions::new("handler", 0, Duration::from_secs(1)),
            Ordered {
                priority: 0,
                stop: false,
                seen: Arc::clone(&seen),
            },
        )
        .build();
    let command = EventEnvelope::new(EventScope::System, EventOrigin::User, Sample(5));
    assert_eq!(
        pipeline.submit(command.clone()).await,
        Err(Failure::ReservationRejected)
    );
    assert_eq!(
        pipeline
            .submit_cancellable(command, Cancellation::default())
            .await,
        Err(Failure::ReservationRejected)
    );
    assert!(
        seen.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
    );
    assert_eq!(Recording::count(&recording.committed), 0);
    assert_eq!(Recording::count(&recording.published), 0);
}
