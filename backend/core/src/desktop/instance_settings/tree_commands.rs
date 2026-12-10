use std::num::NonZeroU16;
use std::time::Duration;

use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase, ReserveError,
};
use axlauncher_scheduler_backend::{Reply, SchedulerError};

use crate::desktop::events::{DesktopEvents, publish_reserved};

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

/// Bounds one queued tree command, including its wait for the lane.
const INSTANCE_LANE: CallbackOptions =
    CallbackOptions::new("instance-tree", 0, Duration::from_secs(30));

/// Identifies an instance tree command in its scheduler lane.
#[derive(Clone, Copy)]
struct TreeRequest;

impl EventPayload for TreeRequest {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

/// Runs `commit` in the scope's lane, then publishes the request's terminal.
///
/// The lane serializes writes per scope and drains on shutdown; the terminal
/// slot is reserved before the write so a commit always has room to settle.
pub(super) fn submit<T: Send + 'static>(
    events: &DesktopEvents,
    scope: EventScope,
    commit: impl FnOnce() -> Result<T, InstanceCommandError> + Send + 'static,
) -> Reply<T, InstanceCommandError> {
    let request = EventEnvelope::new(scope, EventOrigin::User, TreeRequest);
    let cause = *request.metadata();
    let lane = events.clone();
    events.query(request, INSTANCE_LANE, move |TreeRequest| async move {
        let slot = lane.try_reserve(scope).map_err(|error| match error {
            ReserveError::Closed => SchedulerError::Closed,
            ReserveError::TimedOut => SchedulerError::Busy,
        })?;
        let result = tokio::task::spawn_blocking(commit)
            .await
            .map_err(|_| SchedulerError::Interrupted)?;
        let terminal = slot.envelope(
            cause.origin,
            InstanceRequestSettled {
                succeeded: result.is_ok(),
            },
            Some(&cause),
        );
        if publish_reserved(slot, terminal).wait().await.is_err() {
            tracing::debug!(event_id = %cause.id.as_uuid(), "instance tree terminal was not delivered");
        }
        result
    })
}

pub(super) fn edit_error(error: impl std::fmt::Display) -> InstanceCommandError {
    InstanceCommandError::Edit(error.to_string())
}
