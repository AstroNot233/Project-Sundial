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
    Installing,
    Prepared,
    Starting,
    Running,
    Ready,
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
    Stopped,
    StartupFailed(super::StartupFailure),
    Crashed(super::CrashKind),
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
        LaunchFailure::StartupFailed(kind) => (LaunchOutcome::StartupFailed(*kind), None),
        LaunchFailure::Crashed(kind) => (LaunchOutcome::Crashed(*kind), None),
        LaunchFailure::Canceled => (LaunchOutcome::Canceled, None),
    }
}

/// One step of a launch attempt, tied to the attempt by its scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchEvent {
    pub state: LaunchState,
    pub window_shown: bool,
    pub slow_start: bool,
}

/// The one reliable terminal event for a launch attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchTerminal {
    attempt: EventScope,
    outcome: LaunchOutcome,
    reason: Option<String>,
    exit: Option<super::ExitStatusFacts>,
    has_report: bool,
    installed_version: Option<String>,
}

impl LaunchTerminal {
    pub fn has_report(&self) -> bool {
        self.has_report
    }
    pub fn exit(&self) -> Option<super::ExitStatusFacts> {
        self.exit
    }
    pub const fn attempt(&self) -> EventScope {
        self.attempt
    }

    pub const fn outcome(&self) -> LaunchOutcome {
        self.outcome
    }

    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    pub fn installed_version(&self) -> Option<&str> {
        self.installed_version.as_deref()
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

struct ProgressState {
    event: LaunchEvent,
    started: Instant,
}

#[derive(Default)]
struct RunSummary {
    exit: Option<super::ExitStatusFacts>,
    has_report: bool,
    installed_version: Option<String>,
}

pub(super) struct Observation {
    events: DesktopEvents,
    initial: EventMetadata,
    terminal: Option<Reservation>,
    finished: Arc<AtomicBool>,
    delivered: Arc<Mutex<Option<Delivery>>>,
    last: Arc<Mutex<ProgressState>>,
    run: RunSummary,
    started: Instant,
}

impl Observation {
    pub(super) fn new(events: &DesktopEvents, scope: EventScope, terminal: Reservation) -> Self {
        let first = EventEnvelope::new(
            scope,
            EventOrigin::User,
            LaunchEvent {
                state: LaunchState::Requested,
                window_shown: false,
                slow_start: false,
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
            last: Arc::new(Mutex::new(ProgressState {
                event: LaunchEvent {
                    state: LaunchState::Requested,
                    window_shown: false,
                    slow_start: false,
                },
                started: Instant::now(),
            })),
            run: RunSummary::default(),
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

    pub(super) fn record_run(&mut self, exit: super::ExitStatusFacts, has_report: bool) {
        self.run.exit = Some(exit);
        self.run.has_report = has_report;
    }

    pub(super) fn record_installed_version(&mut self, version: &str) {
        self.run.installed_version = Some(version.to_owned());
    }

    pub(super) fn advance(&mut self, state: LaunchState) {
        self.notice(Some(state), None);
    }

    fn notice(&self, state: Option<LaunchState>, signal: Option<axlauncher_spi::game::GameSignal>) {
        publish_progress(
            &self.events,
            &self.initial,
            &self.finished,
            &self.delivered,
            &self.last,
            state,
            signal,
        );
    }

    pub(super) fn game_notice(
        &self,
    ) -> impl Fn(Option<axlauncher_spi::game::GameSignal>) + Send + Sync + 'static {
        let events = self.events.clone();
        let initial = self.initial;
        let finished = Arc::clone(&self.finished);
        let delivered = Arc::clone(&self.delivered);
        let snapshot = Arc::clone(&self.last);
        move |signal| {
            publish_progress(
                &events,
                &initial,
                &finished,
                &delivered,
                &snapshot,
                signal.is_none().then_some(LaunchState::Running),
                signal,
            )
        }
    }

    #[cfg(test)]
    pub(super) fn finish(mut self, outcome: LaunchOutcome, reason: Option<String>) {
        drop(self.close_progress());
        self.publish_terminal(outcome, reason);
    }

    pub(super) async fn finish_after_dispatch(
        mut self,
        outcome: LaunchOutcome,
        reason: Option<String>,
    ) {
        let delivery = self.close_progress();
        if let Some(delivery) = delivery
            && let Err(error) = delivery.wait().await
        {
            tracing::warn!(?error, "launch progress dispatch failed");
        }
        drop(self.close_progress());
        self.publish_terminal(outcome, reason);
    }

    fn close_progress(&self) -> Option<Delivery> {
        let _snapshot = self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.finished.store(true, Ordering::Release);
        self.delivered
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    fn publish_terminal(&mut self, outcome: LaunchOutcome, reason: Option<String>) {
        let Some(terminal) = self.terminal.take() else {
            return;
        };
        let metrics = self.events.metrics();
        metrics
            .counter(match outcome {
                LaunchOutcome::Stopped => metric::LAUNCH_STOPPED,
                LaunchOutcome::StartupFailed(_) => metric::LAUNCH_STARTUP_FAILED,
                LaunchOutcome::Crashed(_) => metric::LAUNCH_CRASHED,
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
                exit: self.run.exit,
                has_report: self.run.has_report,
                installed_version: self.run.installed_version.take(),
            },
            Some(&self.initial),
        );
        publish_reserved(terminal, event);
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
        LaunchState::Installing => 1,
        LaunchState::Prepared => 2,
        LaunchState::Starting => 3,
        LaunchState::Running => 4,
        LaunchState::Ready => 5,
    }
}

fn publish_progress(
    events: &DesktopEvents,
    initial: &EventMetadata,
    finished: &AtomicBool,
    delivered: &Mutex<Option<Delivery>>,
    snapshot: &Mutex<ProgressState>,
    state: Option<LaunchState>,
    signal: Option<axlauncher_spi::game::GameSignal>,
) {
    let mut snapshot = snapshot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if finished.load(Ordering::Acquire) {
        return;
    }
    let previous = snapshot.event;
    if let Some(state) = state
        && rank(state) > rank(snapshot.event.state)
    {
        snapshot.event.state = state;
    }
    match signal {
        Some(axlauncher_spi::game::GameSignal::Ready) => snapshot.event.state = LaunchState::Ready,
        Some(axlauncher_spi::game::GameSignal::WindowShown) => snapshot.event.window_shown = true,
        Some(axlauncher_spi::game::GameSignal::SlowStart) => snapshot.event.slow_start = true,
        Some(axlauncher_spi::game::GameSignal::Spawned(_)) | None => {}
    }
    if previous == snapshot.event {
        return;
    }
    if previous.state != LaunchState::Ready && snapshot.event.state == LaunchState::Ready {
        events
            .metrics()
            .histogram(metric::LAUNCH_READY_DURATION)
            .observe(snapshot.started.elapsed());
    }
    let delivery = events.publish(EventEnvelope::caused_by(
        initial.scope,
        EventOrigin::System,
        snapshot.event,
        initial,
    ));
    *delivered
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = delivery;
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/launching/observe.rs"]
mod tests;
