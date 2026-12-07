// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axlauncher_event::{
    Delivery, EventCategory, EventEnvelope, EventId, EventMetadata, EventOrigin, EventPayload,
    EventScope, LifecyclePhase, Reservation,
};
use axlauncher_observability::{TraceContext, metric};

use super::{DesktopEvents, LaunchFailure};
use crate::desktop::events::publish_reserved;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchState {
    Requested,
    Prepared,
    Starting,
    Running,
}

/// The reason a launch attempt ended, without credentials or session data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchFailureKind {
    NeedsInstall,
    JavaRequired(u32),
    Admission,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchOutcome {
    Exited,
    Failed(LaunchFailureKind),
    Canceled,
}

pub(super) fn failure_details(failure: &LaunchFailure) -> (LaunchOutcome, Option<String>) {
    match failure {
        LaunchFailure::NeedsInstall(reason) => (
            LaunchOutcome::Failed(LaunchFailureKind::NeedsInstall),
            Some(reason.clone()),
        ),
        LaunchFailure::JavaRequired(required) => (
            LaunchOutcome::Failed(LaunchFailureKind::JavaRequired(*required)),
            None,
        ),
        LaunchFailure::Admission(error) => (
            LaunchOutcome::Failed(LaunchFailureKind::Admission),
            Some(error.to_string()),
        ),
        LaunchFailure::Failed(reason) => (
            LaunchOutcome::Failed(LaunchFailureKind::Other),
            Some(reason.clone()),
        ),
        LaunchFailure::Canceled => (LaunchOutcome::Canceled, None),
    }
}

/// One step of a launch attempt, tied to the attempt by its scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchEvent {
    pub state: LaunchState,
}

/// The one reliable terminal event for a launch attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchTerminal {
    attempt: EventScope,
    outcome: LaunchOutcome,
    reason: Option<String>,
}

impl LaunchTerminal {
    pub const fn attempt(&self) -> EventScope {
        self.attempt
    }

    pub const fn outcome(&self) -> LaunchOutcome {
        self.outcome
    }

    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

impl EventPayload for LaunchEvent {
    const CATEGORY: EventCategory = EventCategory::Launch;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl EventPayload for LaunchTerminal {
    const CATEGORY: EventCategory = EventCategory::Launch;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

pub(super) struct Observation {
    events: DesktopEvents,
    initial: EventMetadata,
    terminal: Option<Reservation>,
    finished: Arc<AtomicBool>,
    delivered: Arc<Mutex<Option<Delivery>>>,
    last: LaunchState,
    started: Instant,
}

impl Observation {
    pub(super) fn new(events: &DesktopEvents, scope: EventScope, terminal: Reservation) -> Self {
        let first = EventEnvelope::new(
            scope,
            EventOrigin::User,
            LaunchEvent {
                state: LaunchState::Requested,
            },
        );
        let initial = *first.metadata();
        let delivery = events.publish(first);
        events.metrics().counter(metric::LAUNCH_STARTED).inc();
        Self {
            events: events.clone(),
            initial,
            terminal: Some(terminal),
            finished: Arc::new(AtomicBool::new(false)),
            delivered: Arc::new(Mutex::new(delivery)),
            last: LaunchState::Requested,
            started: Instant::now(),
        }
    }

    pub(super) fn trace(&self) -> TraceContext {
        TraceContext::from_parts(
            self.initial.trace.trace_id,
            self.initial.trace.span_id,
            self.initial.trace.parent_span_id,
        )
    }

    pub(super) const fn scope(&self) -> EventScope {
        self.initial.scope
    }

    pub(super) fn terminal_id(&self) -> EventId {
        self.terminal
            .as_ref()
            .expect("launch terminal reservation")
            .id()
    }

    pub(super) fn advance(&mut self, state: LaunchState) {
        if self.finished.load(Ordering::Acquire) || rank(state) <= rank(self.last) {
            return;
        }
        self.last = state;
        let delivery = self.events.publish(self.event(state));
        *self.delivered.lock().expect("launch delivery") = delivery;
    }

    /// Runs after the child process actually starts.
    pub(super) fn running_notice(&self) -> impl Fn() + Send + Sync + 'static {
        let events = self.events.clone();
        let initial = self.initial;
        let finished = Arc::clone(&self.finished);
        let delivered = Arc::clone(&self.delivered);
        move || publish_running(&events, &initial, &finished, &delivered)
    }

    #[cfg(test)]
    pub(super) fn finish(mut self, outcome: LaunchOutcome, reason: Option<String>) {
        self.finished.store(true, Ordering::Release);
        self.publish_terminal(outcome, reason);
    }

    pub(super) async fn finish_after_dispatch(
        mut self,
        outcome: LaunchOutcome,
        reason: Option<String>,
    ) {
        let delivery = self.delivered.lock().expect("launch delivery").take();
        if let Some(delivery) = delivery {
            let _ = delivery.wait().await;
        }
        self.finished.store(true, Ordering::Release);
        self.publish_terminal(outcome, reason);
    }

    fn publish_terminal(&mut self, outcome: LaunchOutcome, reason: Option<String>) {
        let Some(terminal) = self.terminal.take() else {
            return;
        };
        let metrics = self.events.metrics();
        metrics
            .counter(match outcome {
                LaunchOutcome::Exited => metric::LAUNCH_EXITED,
                LaunchOutcome::Failed(_) => metric::LAUNCH_FAILED,
                LaunchOutcome::Canceled => metric::LAUNCH_CANCELLED,
            })
            .inc();
        metrics
            .histogram(metric::LAUNCH_DURATION)
            .observe(self.started.elapsed());
        let event = terminal.envelope(
            EventOrigin::System,
            LaunchTerminal {
                attempt: self.initial.scope,
                outcome,
                reason,
            },
            Some(&self.initial),
        );
        publish_reserved(terminal, event);
    }

    fn event(&self, state: LaunchState) -> EventEnvelope<LaunchEvent> {
        EventEnvelope::caused_by(
            self.initial.scope,
            EventOrigin::System,
            LaunchEvent { state },
            &self.initial,
        )
    }
}

impl Drop for Observation {
    fn drop(&mut self) {
        if self.finished.swap(true, Ordering::AcqRel) {
            return;
        }
        self.publish_terminal(
            LaunchOutcome::Failed(LaunchFailureKind::Other),
            Some("The launch attempt ended before it reported an outcome.".to_owned()),
        );
    }
}

const fn rank(state: LaunchState) -> u8 {
    match state {
        LaunchState::Requested => 0,
        LaunchState::Prepared => 1,
        LaunchState::Starting => 2,
        LaunchState::Running => 3,
    }
}

fn publish_running(
    events: &DesktopEvents,
    initial: &EventMetadata,
    finished: &AtomicBool,
    delivered: &Mutex<Option<Delivery>>,
) {
    if finished.load(Ordering::Acquire) {
        return;
    }
    let delivery = events.publish(EventEnvelope::caused_by(
        initial.scope,
        EventOrigin::System,
        LaunchEvent {
            state: LaunchState::Running,
        },
        initial,
    ));
    *delivered.lock().expect("launch delivery") = delivery;
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/launching/observe.rs"]
mod tests;
