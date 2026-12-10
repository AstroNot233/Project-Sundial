// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use axlauncher_event::{
    BusConfig, CallbackError, CallbackOptions, DispatchOutcome, EventEnvelope, PostHook,
    Registration, ScopeKind,
};
use axlauncher_worker::{LifecycleObserver, WorkerKind, WorkerLifecycle, WorkerState};

use super::*;

struct Capture(Arc<Mutex<Vec<WorkerEvent>>>);

impl PostHook<WorkerEvent> for Capture {
    async fn after(
        &self,
        event: &EventEnvelope<WorkerEvent>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        self.0.lock().unwrap().push(*event.payload());
        Ok(())
    }
}

#[tokio::test]
async fn host_observations_become_typed_worker_scope_events() {
    let bus = axlauncher_event::EventBus::new(BusConfig::default()).unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let observed = Arc::new(Mutex::new(Vec::new()));
    let _subscription = bus
        .register(
            EventScope::Worker(uuid::Uuid::from_u64_pair(11, WorkerKind::Accounts.code())),
            Registration::post_hook(
                CallbackOptions::new(
                    "worker-lifecycle-test",
                    0,
                    std::time::Duration::from_secs(1),
                ),
                Capture(Arc::clone(&observed)),
            ),
        )
        .unwrap();
    let worker_events = WorkerEvents::install(events);
    worker_events.observe(WorkerLifecycle {
        kind: WorkerKind::Accounts,
        worker: 11,
        state: WorkerState::Ready,
    });
    worker_events.close();
    worker_events.observe(WorkerLifecycle {
        kind: WorkerKind::Accounts,
        worker: 11,
        state: WorkerState::Reap { clean: true },
    });
    bus.shutdown().await;
    assert_eq!(
        *observed.lock().unwrap(),
        [WorkerEvent {
            kind: WorkerKind::Accounts,
            worker: 11,
            state: WorkerState::Ready,
        }]
    );
}

#[test]
fn worker_observations_use_a_worker_scope() {
    let event = WorkerEvent {
        kind: WorkerKind::Accounts,
        worker: 4,
        state: WorkerState::Busy,
    };
    assert_eq!(event.scope().kind(), ScopeKind::Worker);
}

#[tokio::test]
async fn lifecycle_intake_closes_before_bus_shutdown() {
    let bus = axlauncher_event::EventBus::new(BusConfig::new(
        NonZeroUsize::new(4).unwrap(),
        NonZeroUsize::new(4).unwrap(),
        NonZeroUsize::new(16).unwrap(),
        NonZeroUsize::new(16).unwrap(),
        std::num::NonZeroU8::MIN,
    ))
    .unwrap();
    let events = DesktopEvents::with_bus(bus.clone(), &tokio::runtime::Handle::current());
    let worker_events = WorkerEvents::install(events);
    worker_events.close();
    worker_events.observe(WorkerLifecycle {
        kind: WorkerKind::Downloads,
        worker: 2,
        state: WorkerState::Spawn { pid: 1 },
    });
    bus.shutdown().await;
    assert!(
        bus.trace()
            .iter()
            .all(|record| !record.event.kind.payload_type.ends_with("WorkerEvent"))
    );
}
