// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::NonZeroU16;
use std::time::{Duration, Instant};

use super::{DesktopEvents, Progress, worker};
use axlauncher_event::{
    EventCategory, EventEnvelope, EventMetadata, EventOrigin, EventPayload, EventScope,
    LifecyclePhase, Reservation,
};
use uuid::Uuid;

use crate::desktop::events::publish_reserved;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallPurpose {
    Profile,
    GamePreparation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallRetry {
    Requested,
    JavaProvisioned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallState {
    Preparing,
    Started,
    Progress(Progress),
    Retrying(InstallRetry),
    Completed,
    Failed,
    Cancelled,
}

impl InstallState {
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// One step of a desktop install, tied to the attempt by its envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallEvent {
    pub purpose: InstallPurpose,
    pub profile: Option<Uuid>,
    pub state: InstallState,
}

impl EventPayload for InstallEvent {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

pub(super) struct Observation<'a> {
    events: &'a DesktopEvents,
    purpose: InstallPurpose,
    profile: Option<Uuid>,
    initial: EventMetadata,
    last_progress: Option<(Instant, Progress)>,
    cancelled: bool,
}

impl<'a> Observation<'a> {
    pub(super) fn new(
        events: &'a DesktopEvents,
        scope: EventScope,
        purpose: InstallPurpose,
        profile: Option<Uuid>,
        retry: bool,
    ) -> Self {
        let first = EventEnvelope::new(
            scope,
            EventOrigin::User,
            InstallEvent {
                purpose,
                profile,
                state: InstallState::Preparing,
            },
        );
        let initial = *first.metadata();
        events.publish(first);
        let observation = Self {
            events,
            purpose,
            profile,
            initial,
            last_progress: None,
            cancelled: false,
        };
        if retry {
            observation.publish(InstallState::Retrying(InstallRetry::Requested));
        }
        observation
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

    pub(super) fn finish(self, terminal: Reservation, succeeded: bool) {
        let state = if succeeded {
            InstallState::Completed
        } else if self.cancelled {
            InstallState::Cancelled
        } else {
            InstallState::Failed
        };
        let event = terminal.envelope(
            EventOrigin::System,
            self.payload(state),
            Some(&self.initial),
        );
        publish_reserved(terminal, event);
    }

    fn progress(&mut self, progress: Progress, now: Instant) {
        if self.last_progress.is_some_and(|(time, last)| {
            progress == last || now.duration_since(time) < PROGRESS_INTERVAL
        }) {
            return;
        }
        self.last_progress = Some((now, progress));
        self.publish(InstallState::Progress(progress));
    }

    fn publish(&self, state: InstallState) {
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
            profile: self.profile,
            state,
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/installation/observe.rs"]
mod tests;
