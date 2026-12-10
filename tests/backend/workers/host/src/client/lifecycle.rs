// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::{Arc, Mutex};

use super::*;

#[test]
fn a_normal_idle_reap_never_reports_a_crash() {
    let mut machine = LifecycleMachine::new(WorkerKind::Downloads, 7);
    assert_eq!(machine.spawned(41), Some(WorkerState::Spawn { pid: 41 }));
    assert_eq!(machine.ready(), Some(WorkerState::Ready));
    assert_eq!(machine.busy(), Some(WorkerState::Busy));
    assert_eq!(machine.idle(), Some(WorkerState::Idle));
    assert_eq!(machine.drain(), Some(WorkerState::Drain));
    assert_eq!(machine.crash(), None);
    assert_eq!(
        machine.reaped(true),
        Some(WorkerState::Reap { clean: true })
    );
    assert_eq!(machine.reaped(true), None);
}

#[test]
fn an_abnormal_exit_reports_crash_then_an_unclean_reap() {
    let mut machine = LifecycleMachine::new(WorkerKind::Accounts, 3);
    assert_eq!(machine.spawned(99), Some(WorkerState::Spawn { pid: 99 }));
    assert_eq!(machine.ready(), Some(WorkerState::Ready));
    assert_eq!(machine.busy(), Some(WorkerState::Busy));
    assert_eq!(machine.crash(), Some(WorkerState::Crash));
    assert_eq!(machine.drain(), None);
    assert_eq!(machine.crash_before_reap(), None);
    assert_eq!(
        machine.reaped(true),
        Some(WorkerState::Reap { clean: false })
    );
}

#[test]
fn lifecycle_states_are_monotonic() {
    let mut machine = LifecycleMachine::new(WorkerKind::Accounts, 1);
    assert_eq!(machine.ready(), None);
    assert_eq!(machine.busy(), None);
    assert_eq!(machine.idle(), None);
    assert_eq!(machine.reaped(true), None);
    assert_eq!(machine.spawned(12), Some(WorkerState::Spawn { pid: 12 }));
    assert_eq!(machine.spawned(13), None);
    assert_eq!(machine.busy(), None);
    assert_eq!(machine.ready(), Some(WorkerState::Ready));
    assert_eq!(machine.ready(), None);
    assert_eq!(machine.busy(), Some(WorkerState::Busy));
}

#[derive(Default)]
struct Capture(Arc<Mutex<Vec<WorkerLifecycle>>>);

impl LifecycleObserver for Capture {
    fn observe(&self, lifecycle: WorkerLifecycle) {
        self.0.lock().unwrap().push(lifecycle);
    }
}

#[test]
fn closing_a_subscription_stops_host_observations() {
    let observed = Arc::new(Mutex::new(Vec::new()));
    let mut subscription = subscribe_lifecycle(Arc::new(Capture(observed.clone())));
    publish_lifecycle(WorkerKind::Accounts, 5, WorkerState::Ready);
    subscription.close();
    publish_lifecycle(WorkerKind::Accounts, 5, WorkerState::Idle);
    assert_eq!(
        *observed.lock().unwrap(),
        [WorkerLifecycle {
            kind: WorkerKind::Accounts,
            worker: 5,
            state: WorkerState::Ready,
        }]
    );
}

#[test]
fn every_worker_kind_has_a_distinct_identity() {
    let mut codes = WorkerKind::ALL.map(WorkerKind::code).to_vec();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), WorkerKind::ALL.len());
}
