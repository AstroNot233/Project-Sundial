// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::{Arc, mpsc};
use std::time::Duration;

use axlauncher_event::{
    CallbackError, CallbackOptions, DeliveryAttempt, DispatchOutcome, EventDecision, EventHandler,
    HandlerOutcome, PostHook, PreHook, PreOutcome, Registration, TraceOutcome,
};
use axlauncher_observability::metric;
use tokio::sync::Notify;

use super::*;

const DEADLINE: Duration = Duration::from_secs(5);

type Observed = (Stage, StageStatus, EventDecision);

struct Observer(mpsc::Sender<Observed>);

impl PostHook<LifecycleEvent> for Observer {
    async fn after(
        &self,
        event: &EventEnvelope<LifecycleEvent>,
        outcome: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        let event = event.payload();
        self.0
            .send((event.stage, event.status, outcome.decision))
            .unwrap();
        Ok(())
    }
}

fn observe(
    lifecycle: &DesktopLifecycle,
) -> (
    axlauncher_event::ScopedRegistration,
    mpsc::Receiver<Observed>,
) {
    let (observed, receive) = mpsc::channel();
    let registration = lifecycle
        .events()
        .register(
            EventScope::System,
            Registration::post_hook(
                CallbackOptions::new("observe", 0, DEADLINE),
                Observer(observed),
            ),
        )
        .unwrap();
    (registration, receive)
}

const STARTUP: [Stage; 8] = [
    Stage::Boot,
    Stage::Config,
    Stage::Secrets,
    Stage::Storage,
    Stage::Identity,
    Stage::Accounts,
    Stage::ContentProviders,
    Stage::Ready,
];

#[test]
fn lifecycle_is_ordered_idempotent_and_scoped_to_the_application() {
    let mut first = DesktopLifecycle::new().unwrap();
    let mut second = DesktopLifecycle::new().unwrap();
    let (_first_hook, seen) = observe(&first);
    let (_second_hook, other) = observe(&second);
    first.observe(Stage::Ready, StageStatus::Ready);
    for stage in STARTUP {
        first.observe(stage, StageStatus::Ready);
        first.observe(stage, StageStatus::Ready);
    }
    first
        .shutdown_with(|_| {}, || (), |()| {})
        .unwrap()
        .join()
        .unwrap();
    assert!(
        first
            .shutdown_with(|_| {}, || (), |()| panic!("duplicate shutdown"))
            .is_none()
    );
    first.observe(Stage::Boot, StageStatus::Ready);
    second.observe(Stage::Boot, StageStatus::Ready);
    second.observe(Stage::Config, StageStatus::Failed);
    second
        .shutdown_with(|_| {}, || (), |()| {})
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(
        seen.try_iter().map(|(stage, ..)| stage).collect::<Vec<_>>(),
        [STARTUP.as_slice(), &[Stage::Shutdown]].concat()
    );
    assert_eq!(
        other.try_iter().collect::<Vec<_>>(),
        [
            (Stage::Boot, StageStatus::Ready, EventDecision::Allowed),
            (Stage::Config, StageStatus::Failed, EventDecision::Allowed),
            (
                Stage::Shutdown,
                StageStatus::Closing,
                EventDecision::Allowed
            ),
        ]
    );
}

struct Decide;

impl PreHook<LifecycleEvent> for Decide {
    async fn before(
        &self,
        event: &EventEnvelope<LifecycleEvent>,
    ) -> Result<PreOutcome, CallbackError> {
        Ok(match event.payload().stage {
            Stage::Config => PreOutcome::Veto,
            Stage::Shutdown => PreOutcome::Cancel,
            _ => PreOutcome::Continue,
        })
    }
}

struct BrokenObserver;

impl PostHook<LifecycleEvent> for BrokenObserver {
    async fn after(
        &self,
        _: &EventEnvelope<LifecycleEvent>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        Err(CallbackError::Permanent)
    }
}

#[test]
fn lifecycle_hooks_affect_delivery_and_observe_later_stages_after_a_veto() {
    let mut lifecycle = DesktopLifecycle::new().unwrap();
    let (_observe, seen) = observe(&lifecycle);
    let events = lifecycle.events();
    let options = CallbackOptions::new("decide", 5, DEADLINE);
    let _pre = events
        .register(EventScope::System, Registration::pre_hook(options, Decide))
        .unwrap();
    let options = CallbackOptions::new("broken-post", 5, DEADLINE);
    let _failed = events
        .register(
            EventScope::System,
            Registration::post_hook(options, BrokenObserver),
        )
        .unwrap();
    for stage in STARTUP {
        lifecycle.observe(stage, StageStatus::Ready);
    }
    let (flushed, trace) = mpsc::channel();
    let (terminated, workers) = mpsc::channel();
    lifecycle
        .shutdown_with(
            move |bus| flushed.send(bus.trace()).unwrap(),
            || (),
            move |()| terminated.send(()).unwrap(),
        )
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(
        seen.try_iter()
            .filter(|(stage, ..)| matches!(stage, Stage::Config | Stage::Ready | Stage::Shutdown))
            .collect::<Vec<_>>(),
        [
            (Stage::Config, StageStatus::Ready, EventDecision::Vetoed),
            (Stage::Ready, StageStatus::Ready, EventDecision::Allowed),
            (
                Stage::Shutdown,
                StageStatus::Closing,
                EventDecision::Cancelled
            ),
        ]
    );
    assert_eq!(
        trace
            .try_recv()
            .unwrap()
            .iter()
            .filter(|entry| matches!(entry.outcome, TraceOutcome::CallbackFailed(_)))
            .count(),
        STARTUP.len() + 1
    );
    workers.try_recv().unwrap();
}

struct PendingBoot {
    entered: mpsc::Sender<()>,
    release: Arc<Notify>,
}

impl EventHandler<LifecycleEvent> for PendingBoot {
    async fn handle(
        &self,
        event: &EventEnvelope<LifecycleEvent>,
        _: DeliveryAttempt,
    ) -> Result<HandlerOutcome, CallbackError> {
        if event.payload().stage == Stage::Boot {
            self.entered.send(()).unwrap();
            self.release.notified().await;
        }
        Ok(HandlerOutcome::Continue)
    }
}

#[test]
fn shutdown_closes_admission_drains_and_flushes_before_worker_termination() {
    let mut lifecycle = DesktopLifecycle::new().unwrap();
    let events = lifecycle.events();
    let release = Arc::new(Notify::new());
    let (entered, running) = mpsc::channel();
    let options = CallbackOptions::new("pending-boot", 0, DEADLINE);
    let _pending = events
        .register(
            EventScope::System,
            Registration::handler(
                options,
                PendingBoot {
                    entered,
                    release: Arc::clone(&release),
                },
            ),
        )
        .unwrap();
    lifecycle.observe(Stage::Boot, StageStatus::Ready);
    running.recv_timeout(DEADLINE).unwrap();
    lifecycle.observe(Stage::Config, StageStatus::Ready);
    let (send, receive) = mpsc::channel();
    let flushed = send.clone();
    let reaper = lifecycle
        .shutdown_with(
            move |bus| {
                assert_eq!(
                    bus.trace()
                        .iter()
                        .filter(|entry| matches!(entry.outcome, TraceOutcome::Dispatched(_)))
                        .count(),
                    3
                );
                flushed.send("flushed").unwrap();
            },
            || (),
            move |()| send.send("workers stopped").unwrap(),
        )
        .unwrap();
    assert!(
        events
            .publish(notification(Stage::Ready, StageStatus::Ready))
            .is_none()
    );
    assert!(matches!(receive.try_recv(), Err(mpsc::TryRecvError::Empty)));
    release.notify_one();
    reaper.join().unwrap();
    assert_eq!(
        receive.try_iter().collect::<Vec<_>>(),
        ["flushed", "workers stopped"]
    );
}

struct RecordShutdown(Arc<std::sync::Mutex<Vec<&'static str>>>);

impl PostHook<LifecycleEvent> for RecordShutdown {
    async fn after(
        &self,
        event: &EventEnvelope<LifecycleEvent>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        if event.payload().stage == Stage::Shutdown {
            self.0.lock().unwrap().push("drain");
        }
        Ok(())
    }
}

struct StorageHandle(Arc<std::sync::Mutex<Vec<&'static str>>>);

impl Drop for StorageHandle {
    fn drop(&mut self) {
        self.0.lock().unwrap().push("storage");
    }
}

#[test]
fn shutdown_stops_intake_drains_flushes_diagnostics_then_reaps_before_storage_release() {
    let mut lifecycle = DesktopLifecycle::new().unwrap();
    let events = lifecycle.events();
    let order = Arc::new(std::sync::Mutex::new(Vec::new()));
    let _observer = events
        .register(
            EventScope::System,
            Registration::post_hook(
                CallbackOptions::new("shutdown-order", 0, DEADLINE),
                RecordShutdown(Arc::clone(&order)),
            ),
        )
        .unwrap();
    let intake = Arc::clone(&order);
    let flush = Arc::clone(&order);
    let reap = Arc::clone(&order);
    let storage = StorageHandle(Arc::clone(&order));
    lifecycle
        .shutdown_with(
            move |_| flush.lock().unwrap().push("flush"),
            move || {
                intake.lock().unwrap().push("intake");
                storage
            },
            move |storage: StorageHandle| {
                reap.lock().unwrap().push("reap");
                drop(storage);
            },
        )
        .unwrap()
        .join()
        .unwrap();
    let order = order.lock().unwrap();
    let position = |name| order.iter().position(|entry| *entry == name).unwrap();
    assert!(position("intake") < position("flush"));
    assert!(position("intake") < position("drain"));
    assert!(position("drain") < position("flush"));
    assert!(position("drain") < position("reap"));
    assert!(position("flush") < position("reap"));
    assert!(position("reap") < position("storage"));
}

#[test]
fn initialization_failure_cannot_construct_a_desktop_lifecycle() {
    let failure = DesktopEventStartupError::Runtime;
    let result = DesktopLifecycle::with_dispatch(Err(failure));
    assert!(matches!(result, Err(actual) if actual.to_string() == failure.to_string()));
}

struct PanickingLifecycleHook;

impl axlauncher_observability::Hook for PanickingLifecycleHook {
    fn name(&self) -> &'static str {
        "panicking-lifecycle"
    }

    fn event(&self, _: &axlauncher_observability::EventObservation) {
        panic!("hook failure");
    }
}

#[test]
fn panicking_observability_hooks_do_not_block_shutdown() {
    let mut lifecycle = DesktopLifecycle::new().unwrap();
    let metrics = lifecycle.events().metrics();
    let failures = metrics.counter(metric::HOOK_FAILURES).get();
    let admitted = metrics.counter(metric::EVENT_ADMITTED).get();
    let dispatched = metrics.counter(metric::EVENT_DISPATCHED).get();
    let _hook = lifecycle
        .events()
        .hooks()
        .register(Arc::new(PanickingLifecycleHook));

    lifecycle.observe(Stage::Boot, StageStatus::Ready);
    lifecycle
        .shutdown_with(|_| {}, || (), |()| {})
        .unwrap()
        .join()
        .unwrap();

    assert!(metrics.counter(metric::HOOK_FAILURES).get() > failures);
    assert!(metrics.counter(metric::EVENT_ADMITTED).get() > admitted);
    assert!(metrics.counter(metric::EVENT_DISPATCHED).get() > dispatched);
}
