use std::num::NonZeroU16;
use std::path::PathBuf;
use std::time::Duration;

use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, LifecyclePhase,
    ReserveError,
};
use axlauncher_scheduler_backend::{Reply, SchedulerError};

use super::{DataDir, DesktopEvents, Instance, JavaCatalog, JavaCatalogError};
use crate::desktop::data::DataRoot;
use crate::desktop::events::publish_reserved;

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

const JAVA_LANE: CallbackOptions = CallbackOptions::new("java-catalog", 0, Duration::from_secs(30));

/// Reads or edits the Java catalog without running owner code on the view executor.
///
/// Edits run in the root's lane and then publish `JavaRequestSettled`; the
/// terminal slot is reserved before the write so a commit always settles.
pub fn submit(
    data: impl Into<DataRoot>,
    events: &DesktopEvents,
    operation: JavaOperation,
) -> Reply<JavaCatalog, JavaOperationError> {
    let data = data.into().0;
    let scope = events.root_events(data.identity()).scope().event_scope();
    let envelope = EventEnvelope::new(scope, EventOrigin::User, operation);
    if matches!(envelope.payload(), JavaOperation::Refresh) {
        return events.query(envelope, JAVA_LANE, move |_| async move {
            run_blocking(move || super::list(&data).map_err(Into::into)).await
        });
    }
    let cause = *envelope.metadata();
    let lane = events.clone();
    events.query(envelope, JAVA_LANE, move |operation| async move {
        let slot = lane.try_reserve(scope).map_err(|error| match error {
            ReserveError::Closed => SchedulerError::Closed,
            ReserveError::TimedOut => SchedulerError::Busy,
        })?;
        let editor = lane.clone();
        let outcome = run_blocking(move || operation.apply(&data, &editor)).await;
        let terminal = slot.envelope(cause.origin, JavaRequestSettled, Some(&cause));
        if publish_reserved(slot, terminal).wait().await.is_err() {
            tracing::debug!(event_id = %cause.id.as_uuid(), "Java terminal was not delivered");
        }
        outcome
    })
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
