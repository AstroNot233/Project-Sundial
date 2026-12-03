// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Bridges the dependency-free event bus to metrics and lifecycle hooks.

use std::num::NonZeroU16;
use std::sync::Arc;

use axlauncher_event::{
    BusObserver, CallbackCompletion, CallbackObservation, CallbackObserver, CallbackStage,
    DispatchReport, EventCategory, EventMetadata, EventPayload, FailureKind, LifecyclePhase,
    PublishRejection, QueueStats,
};
use axlauncher_observability::{
    Counter, EventObservation, Gauge, Histogram, HookFailure, HookRegistry, Metrics,
    OperationObservation, Outcome, TraceContext, metric,
};
use tokio::sync::mpsc::Sender;

/// A diagnostic fact worth surfacing as a typed event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticKind {
    HookPanicked,
}

/// A bounded, credential-free diagnostic observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstrumentationEvent {
    pub kind: DiagnosticKind,
    pub subject: &'static str,
    pub count: u64,
}

impl EventPayload for InstrumentationEvent {
    const CATEGORY: EventCategory = EventCategory::System;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct DiagnosticSignal {
    pub(super) kind: DiagnosticKind,
    pub(super) subject: &'static str,
    pub(super) count: u64,
}

pub(super) struct Instrumentation {
    metrics: Metrics,
    hooks: HookRegistry,
    event: EventMetrics,
}

impl Instrumentation {
    pub(super) fn new(metrics: Metrics, diagnostics: Sender<DiagnosticSignal>) -> Arc<Self> {
        let sink = Arc::new(move |failure: HookFailure| {
            let signal = DiagnosticSignal {
                kind: DiagnosticKind::HookPanicked,
                subject: failure.hook,
                count: failure.count,
            };
            let dropped = diagnostics.try_send(signal).is_err();
            record_dropped_signal(dropped);
        });
        let hooks = HookRegistry::with_failure_sink(metrics.clone(), Some(sink));
        Arc::new(Self {
            event: EventMetrics::new(&metrics),
            metrics,
            hooks,
        })
    }

    pub(super) fn metrics(&self) -> Metrics {
        self.metrics.clone()
    }

    pub(super) fn hooks(&self) -> HookRegistry {
        self.hooks.clone()
    }
}

fn record_dropped_signal(dropped: bool) {
    if !dropped {
        return;
    }
    Metrics::global().counter(metric::DIAGNOSTICS_DROPPED).inc();
}

impl BusObserver for Instrumentation {
    fn admitted(&self, _event: EventMetadata, queue: QueueStats) {
        self.event.admitted.inc();
        self.event.queued.set(queue.queued as i64);
        self.event.active_scopes.set(queue.active_scopes as i64);
    }

    fn rejected(&self, event: EventMetadata, reason: PublishRejection) {
        self.event.rejected.inc();
        match reason {
            PublishRejection::Closed => self.event.rejected_closed.inc(),
            PublishRejection::ScopeFull => self.event.rejected_scope_full.inc(),
            PublishRejection::ActiveScopesFull => {
                self.event.rejected_active_scopes_full.inc();
            }
            PublishRejection::Duplicate => self.event.rejected_duplicate.inc(),
            PublishRejection::ReservationScope | PublishRejection::ReservationIdentity => {
                self.event.rejected_reservation.inc();
            }
        }
        self.hooks
            .emit_event(&observation(event, Outcome::Rejected));
    }

    fn dispatched(
        &self,
        event: EventMetadata,
        report: DispatchReport,
        elapsed: std::time::Duration,
    ) {
        self.event.dispatched.inc();
        self.event.dispatch_duration.observe(elapsed);
        let outcome = report_outcome(report);
        if outcome == Outcome::Failure {
            self.event.dispatch_failed.inc();
        }
        self.hooks.emit_event(&observation(event, outcome));
    }

    fn interrupted(&self, event: EventMetadata) {
        self.event.interrupted.inc();
        self.hooks.emit_event(&observation(event, Outcome::Failure));
    }
}

impl CallbackObserver for Instrumentation {
    fn finished(
        &self,
        event: EventMetadata,
        stage: CallbackStage,
        _callback: &'static str,
        observation: CallbackObservation,
    ) {
        self.event.callback_duration.observe(observation.elapsed);
        if observation.will_retry {
            self.event.callback_retry.inc();
        }
        let outcome = callback_outcome(observation);
        if outcome == Outcome::Failure {
            self.event.callback_failure.inc();
        }
        self.hooks.emit_operation(&OperationObservation {
            operation: stage_operation(stage),
            trace: trace(event),
            outcome,
            elapsed: observation.elapsed,
        });
    }
}

struct EventMetrics {
    admitted: Counter,
    rejected: Counter,
    interrupted: Counter,
    dispatched: Counter,
    dispatch_failed: Counter,
    queued: Gauge,
    active_scopes: Gauge,
    dispatch_duration: Histogram,
    callback_duration: Histogram,
    callback_failure: Counter,
    callback_retry: Counter,
    rejected_closed: Counter,
    rejected_scope_full: Counter,
    rejected_active_scopes_full: Counter,
    rejected_duplicate: Counter,
    rejected_reservation: Counter,
}

impl EventMetrics {
    fn new(metrics: &Metrics) -> Self {
        Self {
            admitted: metrics.counter(metric::EVENT_ADMITTED),
            rejected: metrics.counter(metric::EVENT_REJECTED),
            interrupted: metrics.counter(metric::EVENT_INTERRUPTED),
            dispatched: metrics.counter(metric::EVENT_DISPATCHED),
            dispatch_failed: metrics.counter(metric::EVENT_DISPATCH_FAILED),
            queued: metrics.gauge(metric::EVENT_QUEUED),
            active_scopes: metrics.gauge(metric::EVENT_ACTIVE_SCOPES),
            dispatch_duration: metrics.histogram(metric::EVENT_DISPATCH_DURATION),
            callback_duration: metrics.histogram(metric::EVENT_CALLBACK_DURATION),
            callback_failure: metrics.counter(metric::EVENT_CALLBACK_FAILURE),
            callback_retry: metrics.counter(metric::EVENT_CALLBACK_RETRY),
            rejected_closed: metrics.counter(metric::EVENT_REJECTED_CLOSED),
            rejected_scope_full: metrics.counter(metric::EVENT_REJECTED_SCOPE_FULL),
            rejected_active_scopes_full: metrics.counter(metric::EVENT_REJECTED_ACTIVE_SCOPES_FULL),
            rejected_duplicate: metrics.counter(metric::EVENT_REJECTED_DUPLICATE),
            rejected_reservation: metrics.counter(metric::EVENT_REJECTED_RESERVATION),
        }
    }
}

fn observation(event: EventMetadata, outcome: Outcome) -> EventObservation {
    EventObservation {
        event_id: event.id.as_uuid(),
        kind: event.kind.payload_type,
        category: event.kind.category.as_str(),
        phase: event.kind.phase.as_str(),
        scope: event.scope.kind().as_str(),
        trace: trace(event),
        outcome,
    }
}

fn trace(event: EventMetadata) -> TraceContext {
    TraceContext::from_parts(
        event.trace.trace_id,
        event.trace.span_id,
        event.trace.parent_span_id,
    )
}

fn report_outcome(report: DispatchReport) -> Outcome {
    match report.outcome.decision {
        axlauncher_event::EventDecision::Vetoed => Outcome::Rejected,
        axlauncher_event::EventDecision::Cancelled => Outcome::Cancelled,
        axlauncher_event::EventDecision::Allowed
            if report.outcome.failed_handlers > 0
                || report.outcome.failed_pre_hooks > 0
                || report.failed_post_hooks > 0 =>
        {
            Outcome::Failure
        }
        axlauncher_event::EventDecision::Allowed => Outcome::Success,
    }
}

fn callback_outcome(observation: CallbackObservation) -> Outcome {
    if observation.will_retry {
        return Outcome::Retry;
    }
    match observation.completion {
        CallbackCompletion::Completed | CallbackCompletion::Stopped => Outcome::Success,
        CallbackCompletion::Vetoed => Outcome::Rejected,
        CallbackCompletion::Cancelled => Outcome::Cancelled,
        CallbackCompletion::Failed(FailureKind::Retryable | FailureKind::TimedOut)
        | CallbackCompletion::Failed(FailureKind::Permanent) => Outcome::Failure,
        CallbackCompletion::Failed(FailureKind::Panicked) => Outcome::Panic,
    }
}

const fn stage_operation(stage: CallbackStage) -> &'static str {
    match stage {
        CallbackStage::Pre => "event.pre",
        CallbackStage::Handler => "event.handler",
        CallbackStage::Post => "event.post",
    }
}
