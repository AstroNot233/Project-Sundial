use std::collections::BTreeSet;

use axlauncher_event::{
    Delivery, EventEnvelope, EventMetadata, EventScope, Reservation, ReserveError,
};
use axlauncher_scheduler_backend::{DispatchObservation, Finalizer, SchedulerError};

use super::command::{ModpackCommand, Prepared};
use super::install::Publication;
use super::suspended::{Suspended, SuspendedAttempt};
use super::{
    ModpackInstallError, ModpackInstallResult, ModpackInstallTerminal, ModpackProgressEvent,
    ModpackTerminalOutcome,
};
use crate::desktop::downloads::{NeedsAction, TaskOutcome};
use crate::desktop::events::{DesktopEvents, fatal_delivery, publish_reserved};
use crate::desktop::instances::DesktopInstances;

pub(super) struct ModpackFinalizer {
    events: DesktopEvents,
    suspended: Suspended,
}

impl ModpackFinalizer {
    pub(super) fn new(events: DesktopEvents, suspended: Suspended) -> Self {
        Self { events, suspended }
    }
}

impl Finalizer<ModpackCommand> for ModpackFinalizer {
    type Slots = Reservation;
    type Committed = ModpackInstallResult;

    fn reserve(
        &self,
        _: &EventEnvelope<ModpackCommand>,
    ) -> Result<Reservation, ModpackInstallError> {
        Ok(self
            .events
            .try_reserve(EventScope::System)
            .map_err(|error| match error {
                ReserveError::Closed => SchedulerError::Closed,
                ReserveError::TimedOut => SchedulerError::Busy,
            })?)
    }

    fn progress(&self, command: &EventMetadata, sample: ModpackProgressEvent) {
        let event = EventEnvelope::caused_by(command.scope, command.origin, sample, command);
        if self.events.publish(event).is_none() {
            tracing::trace!("modpack progress sample was not admitted");
        }
    }

    fn commit(
        &self,
        command: &EventEnvelope<ModpackCommand>,
        prepared: Prepared,
    ) -> futures::future::BoxFuture<'_, Result<ModpackInstallResult, ModpackInstallError>> {
        Box::pin(commit_prepared(
            prepared,
            self.events.clone(),
            *command.metadata(),
            self.suspended.clone(),
        ))
    }

    fn publish(
        &self,
        slot: Reservation,
        command: &EventEnvelope<ModpackCommand>,
        outcome: Result<ModpackInstallResult, ModpackInstallError>,
    ) -> (Delivery, Result<ModpackInstallResult, ModpackInstallError>) {
        let result = outcome.unwrap_or_else(settled_error);
        let metadata = command.metadata();
        let terminal = slot.envelope(metadata.origin, result.terminal.clone(), Some(metadata));
        (publish_reserved(slot, terminal), Ok(result))
    }

    fn observe(&self, observation: DispatchObservation) {
        tracing::debug!(
            event_id = %observation.event_id.as_uuid(),
            handlers = observation.handlers,
            elapsed = ?observation.elapsed,
            "modpack command dispatched"
        );
    }

    fn diverged(&self, command: &EventMetadata, reason: &str) -> ! {
        fatal_delivery(command, reason)
    }
}

async fn commit_prepared(
    prepared: Prepared,
    events: DesktopEvents,
    metadata: EventMetadata,
    suspended: Suspended,
) -> Result<ModpackInstallResult, ModpackInstallError> {
    let result = tokio::task::spawn_blocking(move || {
        let prepared = match prepared {
            Prepared::Install(install) if install.is_upgrade() => {
                return finish(install.publish_upgrade(&events), &suspended, &events);
            }
            Prepared::Install(install) => install,
            Prepared::Options(waiting) => return finish_options(waiting, &suspended, &events),
            Prepared::Review(waiting) => return finish_review(waiting, &suspended, &events),
        };
        let publication = prepared.publish(
            |data| DesktopInstances::new(data, &events),
            |pack, data, target, record| {
                let instance = pack.instance_id();
                pack.publish(data, &events, target, &metadata, record)
                    .map(|_| instance)
            },
            &metadata,
        );
        finish(publication, &suspended, &events)
    })
    .await;
    match result {
        Ok(installed) => Ok(installed),
        Err(_) => fatal_delivery(&metadata, "modpack finalization was interrupted"),
    }
}

pub(super) fn finish_options(
    mut waiting: Box<super::options::AwaitingOptions>,
    suspended: &Suspended,
    events: &DesktopEvents,
) -> ModpackInstallResult {
    let options = if waiting.upgrade.is_some() {
        waiting.options.clone()
    } else {
        std::mem::take(&mut waiting.options)
    };
    let preselected = options
        .iter()
        .filter(|option| waiting.catalog.link.options.contains(option.id()))
        .map(|option| option.id().to_owned())
        .collect();
    let count = options.len();
    if !waiting
        .owner
        .needs_action(NeedsAction::ChooseOptions { count })
    {
        waiting.owner.finish(TaskOutcome::Cancelled);
        return settled(ModpackTerminalOutcome::Cancelled);
    }
    ModpackInstallResult {
        terminal: ModpackInstallTerminal {
            outcome: ModpackTerminalOutcome::NeedsOptions { count },
        },
        manual_files: Vec::new(),
        options,
        preselected,
        review: None,
        resume: Some(suspended.keep(SuspendedAttempt::Options(waiting), events)),
    }
}

fn finish_review(
    waiting: Box<super::upgrade::AwaitingReview>,
    suspended: &Suspended,
    events: &DesktopEvents,
) -> ModpackInstallResult {
    if !waiting.waiting.owner.needs_action(NeedsAction::Review) {
        waiting.waiting.owner.finish(TaskOutcome::Cancelled);
        return settled(ModpackTerminalOutcome::Cancelled);
    }
    let mut result = settled(ModpackTerminalOutcome::NeedsReview);
    result.review = Some(waiting.review.clone());
    result.resume = Some(suspended.keep(SuspendedAttempt::Review(waiting), events));
    result
}

fn finish(
    publication: Publication,
    suspended: &Suspended,
    events: &DesktopEvents,
) -> ModpackInstallResult {
    match publication {
        Publication::Settled(outcome) => settled(outcome),
        Publication::NeedsFiles {
            pending,
            manual_files,
            error,
        } => ModpackInstallResult {
            terminal: ModpackInstallTerminal {
                outcome: ModpackTerminalOutcome::NeedsFiles {
                    manual_files: manual_files.len(),
                    error,
                },
            },
            manual_files,
            options: Vec::new(),
            preselected: BTreeSet::new(),
            review: None,
            resume: Some(suspended.keep(*pending, events)),
        },
    }
}

fn settled(outcome: ModpackTerminalOutcome) -> ModpackInstallResult {
    ModpackInstallResult {
        terminal: ModpackInstallTerminal { outcome },
        manual_files: Vec::new(),
        options: Vec::new(),
        preselected: BTreeSet::new(),
        review: None,
        resume: None,
    }
}

fn settled_error(error: ModpackInstallError) -> ModpackInstallResult {
    let outcome = match error {
        ModpackInstallError::Scheduler(SchedulerError::Cancelled) => {
            ModpackTerminalOutcome::Cancelled
        }
        ModpackInstallError::UpgradeDrift => ModpackTerminalOutcome::UpgradeDrift,
        error => ModpackTerminalOutcome::Failed {
            reason: error.to_string(),
        },
    };
    settled(outcome)
}
