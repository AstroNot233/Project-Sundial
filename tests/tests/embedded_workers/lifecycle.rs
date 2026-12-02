// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_worker::{
    LifecycleObserver, LifecycleSubscription, WorkerKind, WorkerLifecycle, WorkerState,
    subscribe_lifecycle,
};

use super::process_control::kill;
use super::*;

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn worker_lifecycle_distinguishes_idle_reap_from_crash() {
    let fixture = Fixture::new();
    let idle = capture_lifecycle();
    let worker = fixture.downloads();
    let destination = fixture.data.path(DataPath::Root).join("lifecycle.bin");
    let (url, _server) = local_file(false);
    let mut request = worker
        .request(&fixture.data, transfer(&url, &destination))
        .unwrap();
    run(finish(&mut request)).unwrap();
    worker.close_and_wait();
    fixture.wait_for_cleanup();
    let states = idle.states();
    assert!(states.contains(&WorkerState::Ready), "{states:?}");
    assert!(states.contains(&WorkerState::Busy), "{states:?}");
    assert!(states.contains(&WorkerState::Idle), "{states:?}");
    assert!(states.contains(&WorkerState::Drain), "{states:?}");
    assert!(
        states.contains(&WorkerState::Reap { clean: true }),
        "{states:?}"
    );
    assert!(!states.contains(&WorkerState::Crash), "{states:?}");

    let crashed = capture_lifecycle();
    let worker = fixture.downloads();
    let destination = fixture.data.path(DataPath::Root).join("crash.bin");
    let (url, stalled) = local_file(true);
    let mut request = worker
        .request(&fixture.data, transfer(&url, &destination))
        .unwrap();
    stalled.ready.recv_timeout(DEADLINE).unwrap();
    kill(worker.running_id().unwrap());
    assert!(run(finish(&mut request)).is_err());
    worker.close_and_wait();
    fixture.wait_for_cleanup();
    let states = crashed.states();
    let crash = states.iter().position(|state| *state == WorkerState::Crash);
    let reap = states
        .iter()
        .position(|state| *state == WorkerState::Reap { clean: false });
    assert!(crash.is_some(), "{states:?}");
    assert!(reap.is_some(), "{states:?}");
    assert!(crash < reap, "{states:?}");
}

struct LifecycleCapture {
    events: std::sync::Arc<std::sync::Mutex<Vec<WorkerLifecycle>>>,
    _subscription: LifecycleSubscription,
}

impl LifecycleCapture {
    fn states(&self) -> Vec<WorkerState> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|event| event.kind == WorkerKind::Downloads)
            .map(|event| event.state)
            .collect()
    }
}

struct Capture(std::sync::Arc<std::sync::Mutex<Vec<WorkerLifecycle>>>);

impl LifecycleObserver for Capture {
    fn observe(&self, lifecycle: WorkerLifecycle) {
        self.0.lock().unwrap().push(lifecycle);
    }
}

fn capture_lifecycle() -> LifecycleCapture {
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let subscription = subscribe_lifecycle(std::sync::Arc::new(Capture(events.clone())));
    LifecycleCapture {
        events,
        _subscription: subscription,
    }
}
