use std::any::TypeId;
use std::num::NonZeroU8;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Instant;

use tokio::sync::oneshot;
use tracing::Instrument;

use crate::contract::{EventEnvelope, EventMetadata, EventPayload};
use crate::diagnostics::{
    CallbackCompletion, CallbackFailure, CallbackObservation, CallbackStage, DispatchOutcome,
    DispatchReport, EventDecision, FailureKind, Trace, TraceOutcome,
};
use crate::registration::{
    DeliveryAttempt, ErasedEnvelope, HandlerOutcome, PreOutcome, Registration,
};

pub(crate) struct Job {
    event: Box<ErasedEnvelope>,
    metadata: EventMetadata,
    receipt: oneshot::Sender<DispatchReport>,
    reliable: Interruption,
}

#[derive(Default)]
pub(crate) struct Interruption(Option<(EventMetadata, fn(&EventMetadata))>);

impl Interruption {
    pub(crate) fn new(event: EventMetadata, report: fn(&EventMetadata)) -> Self {
        Self(Some((event, report)))
    }
}

impl Drop for Interruption {
    fn drop(&mut self) {
        if let Some((event, report)) = self.0 {
            report(&event);
        }
    }
}

impl Job {
    pub(crate) fn new<E: EventPayload>(
        event: EventEnvelope<E>,
        receipt: oneshot::Sender<DispatchReport>,
        reliable: Interruption,
    ) -> Self {
        Self {
            metadata: *event.metadata(),
            event: Box::new(event),
            receipt,
            reliable,
        }
    }

    pub(crate) const fn metadata(&self) -> EventMetadata {
        self.metadata
    }

    pub(crate) fn event_type(&self) -> TypeId {
        self.event.as_ref().type_id()
    }

    pub(crate) async fn dispatch(
        &self,
        trace: &Trace,
        attempts: NonZeroU8,
        callbacks: &[Arc<Registration>],
    ) -> DispatchReport {
        dispatch(
            self.event.as_ref(),
            self.metadata,
            trace,
            attempts,
            callbacks,
        )
        .await
    }

    pub(crate) fn finish(mut self, report: DispatchReport) {
        self.reliable.0 = None;
        let _ = self.receipt.send(report);
    }
}

struct Dispatch<'a> {
    event: &'a ErasedEnvelope,
    metadata: EventMetadata,
    trace: &'a Trace,
    attempts: NonZeroU8,
}

async fn dispatch(
    event: &ErasedEnvelope,
    metadata: EventMetadata,
    trace: &Trace,
    attempts: NonZeroU8,
    callbacks: &[Arc<Registration>],
) -> DispatchReport {
    let dispatch = Dispatch {
        event,
        metadata,
        trace,
        attempts,
    };
    let mut outcome = DispatchOutcome {
        decision: EventDecision::Allowed,
        stopped_by: None,
        successful_handlers: 0,
        failed_handlers: 0,
        failed_pre_hooks: 0,
    };
    for registration in callbacks {
        if !dispatch.advance(registration, &mut outcome).await {
            break;
        }
    }
    DispatchReport {
        outcome,
        failed_post_hooks: observe(&dispatch, callbacks, outcome).await,
    }
}

impl Dispatch<'_> {
    async fn advance(&self, registration: &Registration, outcome: &mut DispatchOutcome) -> bool {
        match registration.key().stage {
            CallbackStage::Pre => {
                let started = Instant::now();
                self.notify_started(registration);
                let span = callback_span(self.metadata, registration, "pre", None);
                let result = registration
                    .run_pre(self.event)
                    .instrument(span.clone())
                    .await;
                self.notify_finished(
                    registration,
                    pre_completion(&result),
                    started.elapsed(),
                    None,
                    false,
                );
                self.apply_pre_result(registration, result, outcome);
            }
            CallbackStage::Handler => {
                let result = deliver(self, registration).await;
                Self::apply_handler_result(registration, result, outcome);
            }
            CallbackStage::Post => return false,
        }
        outcome.decision == EventDecision::Allowed && outcome.stopped_by.is_none()
    }

    fn apply_handler_result(
        registration: &Registration,
        result: Option<HandlerOutcome>,
        outcome: &mut DispatchOutcome,
    ) {
        match result {
            Some(HandlerOutcome::Continue) => outcome.successful_handlers += 1,
            Some(HandlerOutcome::StopPropagation) => {
                outcome.successful_handlers += 1;
                outcome.stopped_by = Some(registration.key().id);
            }
            None => outcome.failed_handlers += 1,
        }
    }

    fn apply_pre_result(
        &self,
        registration: &Registration,
        result: Result<PreOutcome, FailureKind>,
        outcome: &mut DispatchOutcome,
    ) {
        match result {
            Ok(PreOutcome::Continue) => {}
            Ok(PreOutcome::Veto) => outcome.decision = EventDecision::Vetoed,
            Ok(PreOutcome::Cancel) => outcome.decision = EventDecision::Cancelled,
            Err(kind) => {
                outcome.failed_pre_hooks += 1;
                self.record_failure(registration, NonZeroU8::MIN, kind, false);
            }
        }
    }

    fn record_failure(
        &self,
        registration: &Registration,
        attempt: NonZeroU8,
        kind: FailureKind,
        will_retry: bool,
    ) {
        let key = registration.key();
        self.trace.record(
            self.metadata,
            TraceOutcome::CallbackFailed(CallbackFailure {
                stage: key.stage,
                callback: key.id,
                attempt,
                kind,
                will_retry,
            }),
        );
    }

    fn notify_started(&self, registration: &Registration) {
        let Some(observer) = registration.observer() else {
            return;
        };
        let metadata = self.metadata;
        let key = registration.key();
        let _ = catch_unwind(AssertUnwindSafe(|| {
            observer.started(metadata, key.stage, key.id);
        }));
    }

    fn notify_finished(
        &self,
        registration: &Registration,
        completion: CallbackCompletion,
        elapsed: std::time::Duration,
        attempt: Option<NonZeroU8>,
        will_retry: bool,
    ) {
        let Some(observer) = registration.observer() else {
            return;
        };
        let metadata = self.metadata;
        let key = registration.key();
        let observation = CallbackObservation {
            completion,
            elapsed,
            attempt,
            will_retry,
        };
        let _ = catch_unwind(AssertUnwindSafe(|| {
            observer.finished(metadata, key.stage, key.id, observation);
        }));
    }
}

async fn deliver(dispatch: &Dispatch<'_>, registration: &Registration) -> Option<HandlerOutcome> {
    for number in 1..=dispatch.attempts.get() {
        let attempt = DeliveryAttempt {
            number: NonZeroU8::new(number).expect("attempts start at one"),
            limit: dispatch.attempts,
        };
        let started = Instant::now();
        dispatch.notify_started(registration);
        let span = callback_span(
            dispatch.metadata,
            registration,
            "handler",
            Some(attempt.number),
        );
        let result = registration
            .run_handler(dispatch.event, attempt)
            .instrument(span.clone())
            .await;
        dispatch.notify_finished(
            registration,
            handler_completion(&result),
            started.elapsed(),
            Some(attempt.number),
            matches!(&result, Err(FailureKind::Retryable | FailureKind::TimedOut))
                && attempt.number < attempt.limit,
        );
        let kind = match result {
            Ok(outcome) => return Some(outcome),
            Err(kind) => kind,
        };
        span.in_scope(|| record_failure(kind, number < dispatch.attempts.get()));
        let retry = matches!(kind, FailureKind::Retryable | FailureKind::TimedOut)
            && attempt.number < attempt.limit;
        dispatch.record_failure(registration, attempt.number, kind, retry);
        if !retry {
            break;
        }
    }
    None
}

async fn observe(
    dispatch: &Dispatch<'_>,
    callbacks: &[Arc<Registration>],
    outcome: DispatchOutcome,
) -> usize {
    let mut failures = 0;
    for registration in callbacks {
        if registration.key().stage != CallbackStage::Post {
            continue;
        }
        let started = Instant::now();
        dispatch.notify_started(registration);
        let span = callback_span(dispatch.metadata, registration, "post", None);
        let result = registration
            .run_post(dispatch.event, outcome)
            .instrument(span)
            .await;
        dispatch.notify_finished(
            registration,
            post_completion(&result),
            started.elapsed(),
            None,
            false,
        );
        if let Err(kind) = result {
            failures += 1;
            tracing::warn!(
                stage = "post",
                callback = registration.key().id,
                failure = ?kind,
                "event callback failed"
            );
            dispatch.record_failure(registration, NonZeroU8::MIN, kind, false);
        }
    }
    failures
}

fn callback_span(
    metadata: EventMetadata,
    registration: &Registration,
    stage: &'static str,
    attempt: Option<NonZeroU8>,
) -> tracing::Span {
    let key = registration.key();
    tracing::info_span!(
        "event.callback",
        stage = stage,
        callback = key.id,
        event_id = %metadata.id.as_uuid(),
        trace_id = %metadata.trace.trace_id,
        span_id = metadata.trace.span_id,
        attempt = ?attempt,
    )
}

fn pre_completion(result: &Result<PreOutcome, FailureKind>) -> CallbackCompletion {
    match result {
        Ok(PreOutcome::Continue) => CallbackCompletion::Completed,
        Ok(PreOutcome::Veto) => CallbackCompletion::Vetoed,
        Ok(PreOutcome::Cancel) => CallbackCompletion::Cancelled,
        Err(kind) => CallbackCompletion::Failed(*kind),
    }
}

fn handler_completion(result: &Result<HandlerOutcome, FailureKind>) -> CallbackCompletion {
    match result {
        Ok(HandlerOutcome::Continue) => CallbackCompletion::Completed,
        Ok(HandlerOutcome::StopPropagation) => CallbackCompletion::Stopped,
        Err(kind) => CallbackCompletion::Failed(*kind),
    }
}

fn post_completion(result: &Result<(), FailureKind>) -> CallbackCompletion {
    match result {
        Ok(()) => CallbackCompletion::Completed,
        Err(kind) => CallbackCompletion::Failed(*kind),
    }
}

fn record_failure(kind: FailureKind, will_retry: bool) {
    tracing::warn!(
        stage = "callback",
        failure = ?kind,
        will_retry,
        "event callback failed"
    );
}
