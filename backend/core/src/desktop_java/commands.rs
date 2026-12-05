use std::num::NonZeroU16;
use std::path::PathBuf;
use std::time::Duration;

use axlauncher_event::{
    CallbackOptions, Delivery, EventCategory, EventEnvelope, EventMetadata, EventOrigin,
    EventPayload, HandlerOutcome, LifecyclePhase, Reservation, ReserveError,
};
use axlauncher_scheduler_backend::{
    Command, CommandContext, DispatchObservation, Finalizer, Handler, Reply, SchedulerError,
};
use futures::future::BoxFuture;

use super::{DataDir, DataPath, DesktopEvents, Instance, JavaCatalog, JavaCatalogError};
use crate::desktop::data::DataRoot;
use crate::desktop::events::{fatal_delivery, publish_reserved};

/// Desktop operations on the per-root Java catalog.
#[derive(Clone)]
pub enum JavaOperation {
    Startup,
    Refresh,
    Discover,
    Add(PathBuf),
    Remove(PathBuf),
    Prefer {
        major: u32,
        path: PathBuf,
    },
    Select {
        profile: String,
        path: Option<PathBuf>,
    },
    SelectMinecraft {
        instance: Box<Instance>,
        path: Option<PathBuf>,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum JavaOperationError {
    #[error(transparent)]
    LoadOrSave(#[from] JavaCatalogError),
    #[error("Java settings were saved. Reload the launcher data to see them. {0}")]
    RefreshAfterSave(JavaCatalogError),
    #[error(transparent)]
    Scheduler(#[from] SchedulerError),
}

#[derive(Clone, Copy)]
pub struct JavaRequestSettled;

impl EventPayload for JavaRequestSettled {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Completed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl EventPayload for JavaOperation {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl Command for JavaOperation {
    type Progress = ();
    type Prepared = Self;
    type Output = JavaCatalog;
    type Error = JavaOperationError;
}

const JAVA_HANDLER: CallbackOptions =
    CallbackOptions::new("java-catalog", 0, Duration::from_secs(30));

/// Reads or edits the Java catalog without running owner code on the view executor.
pub fn submit(
    data: impl Into<DataRoot>,
    events: &DesktopEvents,
    operation: JavaOperation,
) -> Reply<JavaCatalog, JavaOperationError> {
    let data = data.into().0;
    let scope = events
        .root_events(data.path(DataPath::Root))
        .scope()
        .event_scope();
    let envelope = EventEnvelope::new(scope, EventOrigin::User, operation);
    if matches!(envelope.payload(), JavaOperation::Refresh) {
        return events.query(envelope, JAVA_HANDLER, move |_| async move {
            run_blocking(move || super::list(&data).map_err(Into::into)).await
        });
    }
    events
        .command_pipeline(
            JavaFinalizer {
                data,
                events: events.clone(),
            },
            JAVA_HANDLER,
            JavaHandler,
        )
        .submit(envelope)
}

struct JavaHandler;

impl Handler<JavaOperation> for JavaHandler {
    fn handle<'work>(
        &'work self,
        command: &'work EventEnvelope<JavaOperation>,
        _: CommandContext<()>,
        prepared: &'work mut Option<JavaOperation>,
    ) -> BoxFuture<'work, Result<HandlerOutcome, JavaOperationError>> {
        Box::pin(async move {
            *prepared = Some(command.payload().clone());
            Ok(HandlerOutcome::Continue)
        })
    }
}

struct JavaFinalizer {
    data: DataDir,
    events: DesktopEvents,
}

impl Finalizer<JavaOperation> for JavaFinalizer {
    type Slots = Reservation;
    type Committed = JavaCatalog;

    fn reserve(
        &self,
        command: &EventEnvelope<JavaOperation>,
    ) -> Result<Self::Slots, JavaOperationError> {
        Ok(self
            .events
            .try_reserve(command.metadata().scope)
            .map_err(|error| match error {
                ReserveError::Closed => SchedulerError::Closed,
                ReserveError::TimedOut => SchedulerError::Busy,
            })?)
    }

    fn commit(
        &self,
        _: &EventEnvelope<JavaOperation>,
        operation: JavaOperation,
    ) -> BoxFuture<'_, Result<Self::Committed, JavaOperationError>> {
        let data = self.data.clone();
        let events = self.events.clone();
        Box::pin(run_blocking(move || operation.apply(&data, &events)))
    }

    fn publish(
        &self,
        slot: Self::Slots,
        command: &EventEnvelope<JavaOperation>,
        outcome: Result<Self::Committed, JavaOperationError>,
    ) -> (Delivery, Result<JavaCatalog, JavaOperationError>) {
        let terminal = slot.envelope(
            command.metadata().origin,
            JavaRequestSettled,
            Some(command.metadata()),
        );
        (publish_reserved(slot, terminal), outcome)
    }

    fn observe(&self, observation: DispatchObservation) {
        tracing::debug!(event_id = %observation.event_id.as_uuid(), elapsed = ?observation.elapsed, "Java catalog command settled");
    }

    fn diverged(&self, command: &EventMetadata, reason: &str) -> ! {
        fatal_delivery(command, reason)
    }
}

impl JavaOperation {
    fn apply(
        self,
        data: &DataDir,
        events: &DesktopEvents,
    ) -> Result<JavaCatalog, JavaOperationError> {
        match self {
            Self::Refresh => return super::list(data).map_err(Into::into),
            Self::Startup => return super::startup(data).map_err(Into::into),
            Self::Discover => return super::discover(data).map_err(Into::into),
            Self::Add(path) => super::add(data, &path).map(|_| ()),
            Self::Remove(path) => super::remove(data, events, &path).map(|_| ()),
            Self::Prefer { major, path } => super::set_preferred(data, major, &path),
            Self::Select { profile, path } => {
                super::set_profile_preference(data, events, &profile, path.as_deref())
            }
            Self::SelectMinecraft { instance, path } => {
                super::set_minecraft_preference(data, events, &instance, path.as_deref())
            }
        }?;
        super::list(data).map_err(JavaOperationError::RefreshAfterSave)
    }
}

async fn run_blocking(
    work: impl FnOnce() -> Result<JavaCatalog, JavaOperationError> + Send + 'static,
) -> Result<JavaCatalog, JavaOperationError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| SchedulerError::Interrupted)?
}
