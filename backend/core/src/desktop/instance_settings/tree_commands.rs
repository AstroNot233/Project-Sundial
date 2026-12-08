use std::num::NonZeroU16;
use std::time::Duration;

use axlauncher_event::{
    CallbackOptions, Delivery, EventCategory, EventEnvelope, EventMetadata, EventOrigin,
    EventPayload, HandlerOutcome, LifecyclePhase, Reservation, ReserveError,
};
use axlauncher_scheduler_backend::{
    Command, CommandContext, DispatchObservation, Finalizer, Handler, Reply, SchedulerError,
};
use futures::future::BoxFuture;

use crate::desktop::events::DesktopEvents;
use crate::desktop::events::{fatal_delivery, publish_reserved};

#[derive(Debug, thiserror::Error)]
pub enum InstanceCommandError {
    #[error(transparent)]
    Scheduler(#[from] SchedulerError),
    #[error("{0}")]
    Edit(String),
    #[error("This instance is linked to a modpack. Unlink it before turning off isolation.")]
    Linked,
}

/// The reliable terminal for an admitted instance tree command.
#[derive(Clone, Copy)]
pub struct InstanceRequestSettled {
    succeeded: bool,
}

impl InstanceRequestSettled {
    pub fn succeeded(&self) -> bool {
        self.succeeded
    }
}

impl EventPayload for InstanceRequestSettled {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

const INSTANCE_HANDLER: CallbackOptions =
    CallbackOptions::new("instance-tree", 0, Duration::from_secs(30));

type Commit<T> = Box<dyn FnOnce() -> Result<T, InstanceCommandError> + Send>;
struct TreeCommand<T>(std::sync::Mutex<Option<Commit<T>>>);

impl<T: Send + 'static> EventPayload for TreeCommand<T> {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl<T: Send + 'static> Command for TreeCommand<T> {
    type Progress = ();
    type Prepared = Commit<T>;
    type Output = T;
    type Error = InstanceCommandError;
}

struct InstanceHandler;

impl<T: Send + 'static> Handler<TreeCommand<T>> for InstanceHandler {
    fn handle<'work>(
        &'work self,
        command: &'work EventEnvelope<TreeCommand<T>>,
        _: CommandContext<()>,
        prepared: &'work mut Option<Commit<T>>,
    ) -> BoxFuture<'work, Result<HandlerOutcome, InstanceCommandError>> {
        Box::pin(async move {
            *prepared = command.payload().0.lock().expect("instance request").take();
            Ok(HandlerOutcome::Continue)
        })
    }
}

struct InstanceFinalizer(DesktopEvents);

impl<T: Send + 'static> Finalizer<TreeCommand<T>> for InstanceFinalizer {
    type Slots = Reservation;
    type Committed = T;

    fn reserve(
        &self,
        command: &EventEnvelope<TreeCommand<T>>,
    ) -> Result<Reservation, InstanceCommandError> {
        Ok(self
            .0
            .try_reserve(command.metadata().scope)
            .map_err(|error| match error {
                ReserveError::Closed => SchedulerError::Closed,
                ReserveError::TimedOut => SchedulerError::Busy,
            })?)
    }

    fn commit(
        &self,
        _: &EventEnvelope<TreeCommand<T>>,
        commit: Commit<T>,
    ) -> BoxFuture<'_, Result<T, InstanceCommandError>> {
        Box::pin(async move {
            tokio::task::spawn_blocking(commit)
                .await
                .map_err(|_| SchedulerError::Interrupted)?
        })
    }

    fn publish(
        &self,
        slot: Reservation,
        command: &EventEnvelope<TreeCommand<T>>,
        result: Result<T, InstanceCommandError>,
    ) -> (Delivery, Result<T, InstanceCommandError>) {
        let terminal = slot.envelope(
            command.metadata().origin,
            InstanceRequestSettled {
                succeeded: result.is_ok(),
            },
            Some(command.metadata()),
        );
        (publish_reserved(slot, terminal), result)
    }

    fn observe(&self, observation: DispatchObservation) {
        tracing::debug!(event_id = %observation.event_id.as_uuid(), elapsed = ?observation.elapsed, "instance tree command settled");
    }

    fn diverged(&self, command: &EventMetadata, reason: &str) -> ! {
        fatal_delivery(command, reason)
    }
}

pub(super) fn submit<T: Send + 'static>(
    events: &DesktopEvents,
    scope: axlauncher_event::EventScope,
    commit: impl FnOnce() -> Result<T, InstanceCommandError> + Send + 'static,
) -> Reply<T, InstanceCommandError> {
    let command = EventEnvelope::new(
        scope,
        EventOrigin::User,
        TreeCommand(std::sync::Mutex::new(Some(Box::new(commit)))),
    );
    events
        .command_pipeline(
            InstanceFinalizer(events.clone()),
            INSTANCE_HANDLER,
            InstanceHandler,
        )
        .submit(command)
}

pub(super) fn edit_error(error: impl std::fmt::Display) -> InstanceCommandError {
    InstanceCommandError::Edit(error.to_string())
}
