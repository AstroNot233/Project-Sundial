// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::future::Future;
use std::time::{Duration, Instant};

use tracing::{Instrument, Level, Span};

use crate::{EventObservation, Outcome, TraceContext};

pub fn operation_span(operation: &'static str, trace: TraceContext) -> Span {
    tracing::info_span!(
        "axlauncher.operation",
        operation = operation,
        trace_id = %trace.trace_id,
        span_id = trace.span_id,
        parent_span_id = ?trace.parent_span_id,
    )
}

pub fn event_span(observation: &EventObservation) -> Span {
    tracing::info_span!(
        "axlauncher.event",
        event_id = %observation.event_id,
        event_kind = observation.kind,
        event_category = observation.category,
        event_phase = observation.phase,
        event_scope = observation.scope,
        trace_id = %observation.trace.trace_id,
        span_id = observation.trace.span_id,
        parent_span_id = ?observation.trace.parent_span_id,
    )
}

pub fn record_outcome(span: &Span, started: Instant, outcome: Outcome) {
    let elapsed = started.elapsed();
    let _entered = span.enter();
    tracing::event!(
        Level::INFO,
        outcome = outcome.as_str(),
        duration_ms = duration_ms(elapsed),
        "operation finished"
    );
}

pub fn record_error(span: &Span, error_kind: &'static str) {
    span.in_scope(|| {
        tracing::warn!(
            outcome = Outcome::Failure.as_str(),
            error_kind = error_kind,
            "operation failed"
        );
    });
}

/// Records an operation when it leaves scope. The default outcome is failure
/// so an early `?` cannot look like a success.
pub struct OperationGuard {
    span: Span,
    started: Instant,
    outcome: Outcome,
}

impl OperationGuard {
    pub fn new(operation: &'static str, trace: TraceContext) -> Self {
        Self {
            span: operation_span(operation, trace),
            started: Instant::now(),
            outcome: Outcome::Failure,
        }
    }

    pub fn enter(&self) -> tracing::span::Entered<'_> {
        self.span.enter()
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn success(mut self) {
        self.outcome = Outcome::Success;
    }

    pub fn finish(mut self, outcome: Outcome) {
        self.outcome = outcome;
    }
}

impl Drop for OperationGuard {
    fn drop(&mut self) {
        record_outcome(&self.span, self.started, self.outcome);
    }
}

/// Instruments one fallible asynchronous operation and records only its
/// bounded outcome, never the error payload.
pub async fn instrument_result<T, E>(
    operation: &'static str,
    trace: TraceContext,
    future: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    let span = operation_span(operation, trace);
    let started = Instant::now();
    let result = future.instrument(span.clone()).await;
    record_outcome(
        &span,
        started,
        if result.is_ok() {
            Outcome::Success
        } else {
            Outcome::Failure
        },
    );
    result
}

fn duration_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}
