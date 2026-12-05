// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::{
    EventObservation, Hook, HookFailure, HookRegistry, Metrics, OperationObservation, Outcome,
    TraceContext, metric,
};

struct CountingHook {
    events: AtomicUsize,
    operations: AtomicUsize,
}

impl Hook for CountingHook {
    fn name(&self) -> &'static str {
        "counting"
    }

    fn event(&self, _: &EventObservation) {
        self.events.fetch_add(1, Ordering::Relaxed);
    }

    fn operation(&self, _: &OperationObservation) {
        self.operations.fetch_add(1, Ordering::Relaxed);
    }
}

struct PanickingHook;

impl Hook for PanickingHook {
    fn name(&self) -> &'static str {
        "panicking"
    }

    fn event(&self, _: &EventObservation) {
        panic!("hook failure");
    }
}

fn event(outcome: Outcome) -> EventObservation {
    EventObservation {
        event_id: uuid::Uuid::new_v4(),
        kind: "test::Event",
        category: "System",
        phase: "Observed",
        scope: "System",
        trace: TraceContext::root(),
        outcome,
    }
}

#[test]
fn hooks_receive_events_and_operations_until_dropped() {
    let metrics = Metrics::default();
    let registry = HookRegistry::new(metrics);
    let hook = Arc::new(CountingHook {
        events: AtomicUsize::new(0),
        operations: AtomicUsize::new(0),
    });
    let handle = registry.register(hook.clone());

    registry.emit_event(&event(Outcome::Success));
    registry.emit_operation(&OperationObservation {
        operation: "install",
        trace: TraceContext::root(),
        outcome: Outcome::Failure,
        elapsed: Duration::from_millis(2),
    });
    assert_eq!(hook.events.load(Ordering::Relaxed), 1);
    assert_eq!(hook.operations.load(Ordering::Relaxed), 1);

    drop(handle);
    registry.emit_event(&event(Outcome::Success));
    assert_eq!(hook.events.load(Ordering::Relaxed), 1);
    assert_eq!(registry.len(), 0);
}

#[test]
fn panicking_hooks_are_isolated_and_reported() {
    let metrics = Metrics::default();
    let failures = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink_failures = Arc::clone(&failures);
    let registry = HookRegistry::with_failure_sink(
        metrics.clone(),
        Some(Arc::new(move |failure: HookFailure| {
            sink_failures.lock().unwrap().push(failure);
        })),
    );
    let _handle = registry.register(Arc::new(PanickingHook));

    registry.emit_event(&event(Outcome::Success));

    assert_eq!(metrics.counter(metric::HOOK_FAILURES).get(), 1);
    let failures = failures.lock().unwrap();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].hook, "panicking");
    assert_eq!(failures[0].operation, "event");
}
