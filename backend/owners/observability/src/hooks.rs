// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use crate::{EventObservation, HookFailure, Metrics, OperationObservation, metric};

/// Observes committed application boundaries without changing their result.
///
/// A hook must be fast and must not publish into the event bus from inside a
/// dispatch callback. A panicking hook is isolated and counted.
pub trait Hook: Send + Sync + 'static {
    fn name(&self) -> &'static str {
        std::any::type_name::<Self>()
    }

    fn event(&self, _observation: &EventObservation) {}

    fn operation(&self, _observation: &OperationObservation) {}
}

/// A registered hook. Dropping it unregisters the hook.
#[must_use = "keep the hook handle alive while observations are wanted"]
pub struct HookHandle {
    id: Option<u64>,
    registry: HookRegistry,
}

impl Drop for HookHandle {
    fn drop(&mut self) {
        let Some(id) = self.id.take() else {
            return;
        };
        self.registry
            .0
            .hooks
            .write()
            .expect("observability hooks")
            .retain(|(candidate, _)| *candidate != id);
    }
}

#[derive(Clone)]
pub struct HookRegistry(Arc<HookInner>);

struct HookInner {
    hooks: RwLock<Vec<(u64, Arc<dyn Hook>)>>,
    metrics: Metrics,
    failure_sink: Option<Arc<dyn Fn(HookFailure) + Send + Sync>>,
    next_id: AtomicU64,
}

impl HookRegistry {
    pub fn new(metrics: Metrics) -> Self {
        Self::with_failure_sink(metrics, None)
    }

    pub fn with_failure_sink(
        metrics: Metrics,
        failure_sink: Option<Arc<dyn Fn(HookFailure) + Send + Sync>>,
    ) -> Self {
        Self(Arc::new(HookInner {
            hooks: RwLock::new(Vec::new()),
            metrics,
            failure_sink,
            next_id: AtomicU64::new(1),
        }))
    }

    pub fn register(&self, hook: Arc<dyn Hook>) -> HookHandle {
        let id = self.0.next_id.fetch_add(1, Ordering::Relaxed);
        self.0
            .hooks
            .write()
            .expect("observability hooks")
            .push((id, hook));
        HookHandle {
            id: Some(id),
            registry: self.clone(),
        }
    }

    pub fn emit_event(&self, observation: &EventObservation) {
        let hooks = self.snapshot();
        for hook in hooks {
            let name = hook.name();
            let result = catch_unwind(AssertUnwindSafe(|| hook.event(observation)));
            self.check(result.is_ok(), name, "event");
        }
    }

    pub fn emit_operation(&self, observation: &OperationObservation) {
        let hooks = self.snapshot();
        for hook in hooks {
            let name = hook.name();
            let result = catch_unwind(AssertUnwindSafe(|| hook.operation(observation)));
            self.check(result.is_ok(), name, observation.operation);
        }
    }

    pub fn len(&self) -> usize {
        self.0.hooks.read().expect("observability hooks").len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn snapshot(&self) -> Vec<Arc<dyn Hook>> {
        self.0
            .hooks
            .read()
            .expect("observability hooks")
            .iter()
            .map(|(_, hook)| Arc::clone(hook))
            .collect()
    }

    fn check(&self, ok: bool, hook: &'static str, operation: &'static str) {
        if !ok {
            self.failure(hook, operation);
        }
    }

    fn failure(&self, hook: &'static str, operation: &'static str) {
        self.0.metrics.counter(metric::HOOK_FAILURES).inc();
        let Some(sink) = &self.0.failure_sink else {
            return;
        };
        let failure = HookFailure {
            hook,
            operation,
            count: 1,
        };
        if catch_unwind(AssertUnwindSafe(|| sink(failure))).is_err() {
            self.0.metrics.counter(metric::HOOK_SINK_FAILURES).inc();
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/observability/src/hooks.rs"]
mod tests;
