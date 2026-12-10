use std::num::NonZeroU16;

use axlauncher_event::{
    EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope, LifecyclePhase,
};
use axlauncher_scheduler_backend::{Reply, SchedulerError};

use crate::desktop::events::DesktopEvents;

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
    events.commit(*request.metadata(), commit, |result| {
        InstanceRequestSettled {
            succeeded: result.is_ok(),
        }
    })
}

pub(super) fn edit_error(error: impl std::fmt::Display) -> InstanceCommandError {
    InstanceCommandError::Edit(error.to_string())
}
