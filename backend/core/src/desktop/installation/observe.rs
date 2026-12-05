// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;
use std::time::{Duration, Instant};

use super::{DesktopEvents, InstallPurpose, Progress, worker};
use crate::desktop::instance_model::InstanceId;
use axlauncher_event::{
    EventCategory, EventEnvelope, EventMetadata, EventOrigin, EventPayload, EventScope,
    LifecyclePhase, Reservation,
};
use axlauncher_observability::{TraceContext, metric};

use crate::desktop::events::publish_reserved;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallRetry {
    Requested,
    JavaProvisioned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallState {
    Requested { retry: bool },
    Started,
    Preparing,
    Downloading { processed: usize, total: usize },
    Loader,
    Processing,
    RuntimeFiles { processed: usize, total: usize },
    Processors,
    Verifying,
    Finalizing,
    Retrying(InstallRetry),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOutcome {
    Ready,
    Failed,
    Canceled,
}

/// One step of a desktop install, tied to the attempt by its envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallEvent {
    pub purpose: InstallPurpose,
    pub instance: Option<InstanceId>,
    pub state: InstallState,
}

/// A terminal in the shared desktop lane with its original attempt identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallTerminal {
    attempt: EventScope,
    purpose: InstallPurpose,
    instance: Option<InstanceId>,
    outcome: InstallOutcome,
    version: Option<String>,
    reason: Option<String>,
}

impl InstallTerminal {
    pub const fn attempt(&self) -> EventScope {
        self.attempt
    }

    pub const fn purpose(&self) -> InstallPurpose {
        self.purpose
    }

    pub const fn instance(&self) -> Option<InstanceId> {
        self.instance
    }

    pub const fn outcome(&self) -> InstallOutcome {
        self.outcome
    }

    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }
}

impl EventPayload for InstallTerminal {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl EventPayload for InstallEvent {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

pub(super) struct Observation<'a> {
    events: &'a DesktopEvents,
    purpose: InstallPurpose,
    instance: Option<InstanceId>,
    initial: EventMetadata,
    terminal: Option<Reservation>,
    last_progress: Option<(Instant, Progress)>,
    started: Instant,
    cancelled: bool,
    finished: bool,
}

impl<'a> Observation<'a> {
    pub(super) fn new(
        events: &'a DesktopEvents,
        scope: EventScope,
        terminal: Reservation,
        purpose: InstallPurpose,
        instance: Option<InstanceId>,
        retry: bool,
    ) -> Self {
        let first = EventEnvelope::new(
            scope,
            EventOrigin::User,
            InstallEvent {
                purpose,
                instance,
                state: InstallState::Requested { retry },
            },
        );
        let initial = *first.metadata();
        events.publish(first);
        events.metrics().counter(metric::INSTALL_STARTED).inc();
        Self {
            events,
            purpose,
            instance,
            initial,
            terminal: Some(terminal),
            last_progress: None,
            started: Instant::now(),
            cancelled: false,
            finished: false,
        }
    }

    pub(super) fn trace(&self) -> TraceContext {
        TraceContext::from_parts(
            self.initial.trace.trace_id,
            self.initial.trace.span_id,
            self.initial.trace.parent_span_id,
        )
    }

    pub(super) fn started(&self) {
        self.publish(InstallState::Started);
    }

    pub(super) fn update(&mut self, update: worker::Update, report: &mut impl FnMut(Progress)) {
        match update {
            worker::Update::Progress(progress) => {
                self.progress(progress, Instant::now());
                report(progress);
            }
            worker::Update::RetryingAfterJava => {
                self.publish(InstallState::Retrying(InstallRetry::JavaProvisioned));
            }
            worker::Update::Cancelled => self.cancelled = true,
        }
    }

    pub(super) const fn was_cancelled(&self) -> bool {
        self.cancelled
    }

    pub(super) fn finish(
        mut self,
        outcome: InstallOutcome,
        version: Option<String>,
        reason: Option<String>,
    ) {
        self.finished = true;
        self.publish_terminal(outcome, version, reason);
    }

    fn publish_terminal(
        &mut self,
        outcome: InstallOutcome,
        version: Option<String>,
        reason: Option<String>,
    ) {
        let Some(terminal) = self.terminal.take() else {
            return;
        };
        let metrics = self.events.metrics();
        metrics
            .counter(match outcome {
                InstallOutcome::Ready => metric::INSTALL_READY,
                InstallOutcome::Failed => metric::INSTALL_FAILED,
                InstallOutcome::Canceled => metric::INSTALL_CANCELLED,
            })
            .inc();
        metrics
            .histogram(metric::INSTALL_DURATION)
            .observe(self.started.elapsed());
        let terminal_event = InstallTerminal {
            attempt: self.initial.scope,
            purpose: self.purpose,
            instance: self.instance,
            outcome,
            version,
            reason,
        };
        let event = terminal.envelope(EventOrigin::System, terminal_event, Some(&self.initial));
        publish_reserved(terminal, event);
    }

    fn progress(&mut self, progress: Progress, now: Instant) {
        if self.last_progress.is_some_and(|(time, last)| {
            last == progress
                || (file_sample(progress).is_some_and(|(processed, total)| processed < total)
                    && std::mem::discriminant(&last) == std::mem::discriminant(&progress)
                    && now.duration_since(time) < PROGRESS_INTERVAL)
        }) {
            return;
        }
        self.last_progress = Some((now, progress));
        self.publish(progress_state(progress));
    }

    fn publish(&self, state: InstallState) {
        if self.finished {
            return;
        }
        self.events.publish(self.event(state));
    }

    fn event(&self, state: InstallState) -> EventEnvelope<InstallEvent> {
        EventEnvelope::caused_by(
            self.initial.scope,
            EventOrigin::System,
            self.payload(state),
            &self.initial,
        )
    }

    fn payload(&self, state: InstallState) -> InstallEvent {
        InstallEvent {
            purpose: self.purpose,
            instance: self.instance,
            state,
        }
    }
}

fn file_sample(progress: Progress) -> Option<(usize, usize)> {
    match progress {
        Progress::Downloading { processed, total }
        | Progress::RuntimeFiles { processed, total } => Some((processed, total)),
        _ => None,
    }
}

fn progress_state(progress: Progress) -> InstallState {
    match progress {
        Progress::Version => InstallState::Preparing,
        Progress::Downloading { processed, total } => {
            InstallState::Downloading { processed, total }
        }
        Progress::Loader => InstallState::Loader,
        Progress::Java => InstallState::Processing,
        Progress::RuntimeFiles { processed, total } => {
            InstallState::RuntimeFiles { processed, total }
        }
        Progress::Processors => InstallState::Processors,
        Progress::CheckingFiles => InstallState::Verifying,
        Progress::Finishing => InstallState::Finalizing,
    }
}

impl Drop for Observation<'_> {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.publish_terminal(
            InstallOutcome::Failed,
            None,
            Some("The install attempt ended before it reported an outcome.".to_owned()),
        );
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/installation/observe.rs"]
mod tests;
