use axlauncher_event::{
    Delivery, EventEnvelope, EventMetadata, EventScope, Reservation, ReserveError,
};
use axlauncher_scheduler_backend::{DispatchObservation, Finalizer, SchedulerError};

use super::command::ModpackCommand;
use super::install::PreparedInstall;
use super::suspended::Suspended;
use super::{
    ModpackInstallError, ModpackInstallResult, ModpackInstallTerminal, ModpackProgressEvent,
    ModpackTerminalOutcome,
};
use crate::desktop::{
    events::{DesktopEvents, fatal_delivery, publish_reserved},
    installation::InstallTarget,
    instances::DesktopInstances,
};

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

    fn reserve(&self, _: &EventEnvelope<ModpackCommand>) -> Result<Reservation, SchedulerError> {
        self.events
            .try_reserve(EventScope::System)
            .map_err(|error| match error {
                ReserveError::Closed => SchedulerError::Closed,
                ReserveError::TimedOut => SchedulerError::Busy,
            })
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
        prepared: PreparedInstall,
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
    prepared: PreparedInstall,
    events: DesktopEvents,
    metadata: EventMetadata,
    suspended: Suspended,
) -> Result<ModpackInstallResult, ModpackInstallError> {
    let result =
        tokio::task::spawn_blocking(move || finish(prepared, &events, &metadata, &suspended)).await;
    match result {
        Ok(installed) => Ok(installed),
        Err(_) => fatal_delivery(&metadata, "modpack finalization was interrupted"),
    }
}

fn finish(
    prepared: PreparedInstall,
    events: &DesktopEvents,
    metadata: &EventMetadata,
    suspended: &Suspended,
) -> ModpackInstallResult {
    let PreparedInstall {
        pending,
        folder,
        mut error,
    } = prepared;
    if error.is_none()
        && pending.pack.is_ready()
        && let Some(version) = &pending.version
    {
        if pending.native_name.is_some() {
            return publish_minecraft(pending, events, metadata);
        }
        let instances = DesktopInstances::new(pending.data.clone(), events);
        match pending
            .pack
            .publish(&instances, &pending.game, version, &folder, metadata)
        {
            Ok(_) => {
                return settled(ModpackTerminalOutcome::Installed {
                    root_data_packs: pending.pack.has_root_data_packs(),
                });
            }
            Err(failure) => error = Some(failure),
        }
    }
    let manual_files = pending.pack.manual_files();
    let resume = suspended.keep(pending, events);
    ModpackInstallResult {
        terminal: ModpackInstallTerminal {
            outcome: ModpackTerminalOutcome::NeedsFiles {
                manual_files: manual_files.len(),
                error,
            },
        },
        manual_files,
        resume: Some(resume),
    }
}

fn publish_minecraft(
    pending: super::install::PendingInstall,
    events: &DesktopEvents,
    metadata: &EventMetadata,
) -> ModpackInstallResult {
    let root_data_packs = pending.pack.has_root_data_packs();
    let published = InstallTarget::for_game(&pending.game)
        .ok_or_else(|| "No supported installer for this game.".to_owned())
        .and_then(|target| {
            pending
                .pack
                .into_minecraft()?
                .publish(&pending.data, events, &target, metadata)
        });
    match published {
        Ok(_) => settled(ModpackTerminalOutcome::Installed { root_data_packs }),
        Err(reason) => settled(ModpackTerminalOutcome::Failed { reason }),
    }
}
fn settled(outcome: ModpackTerminalOutcome) -> ModpackInstallResult {
    ModpackInstallResult {
        terminal: ModpackInstallTerminal { outcome },
        manual_files: Vec::new(),
        resume: None,
    }
}

fn settled_error(error: ModpackInstallError) -> ModpackInstallResult {
    let outcome = match error {
        ModpackInstallError::Scheduler(SchedulerError::Cancelled) => {
            ModpackTerminalOutcome::Cancelled
        }
        error => ModpackTerminalOutcome::Failed {
            reason: error.to_string(),
        },
    };
    settled(outcome)
}
