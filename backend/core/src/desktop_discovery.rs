use std::{num::NonZeroU16, time::Duration};

use axlauncher_event::{
    CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
    LifecyclePhase,
};
use axlauncher_scheduler_backend::{Reply, SchedulerError};
use uuid::Uuid;

use super::content_catalog::{LocalSuggestion, Lookup, Provider, Query, read_lookup, suggestions};
use super::data::DataRoot;
use super::events::DesktopEvents;

/// Catalog requests release their work when the view cancels.
pub fn lookup(
    events: &DesktopEvents,
    paths: Option<DataRoot>,
    provider: Provider,
    query: Query,
    cancelled: impl Future<Output = ()> + Send + 'static,
) -> Reply<Lookup, LookupError> {
    let envelope = EventEnvelope::new(
        EventScope::Installation(Uuid::new_v4()),
        EventOrigin::User,
        LookupRequest {
            paths,
            provider,
            query,
        },
    );
    let options = CallbackOptions::new("content-catalog", 0, Duration::from_secs(30));
    events.query(envelope, options, move |request| async move {
        tokio::task::spawn_blocking(move || {
            read_lookup(request.paths, request.provider, request.query, cancelled)
        })
        .await
        .map_err(|_| SchedulerError::Interrupted)?
        .map_err(LookupError)
    })
}

/// Local name suggestions for the active provider, scheduled beside catalog lookup.
pub fn suggest(
    events: &DesktopEvents,
    paths: Option<DataRoot>,
    provider: Provider,
    term: String,
) -> Reply<Vec<LocalSuggestion>, LookupError> {
    let event = EventEnvelope::new(
        EventScope::Installation(Uuid::new_v4()),
        EventOrigin::User,
        SuggestRequest {
            paths,
            provider,
            term,
        },
    );
    let options = CallbackOptions::new("content-suggestions", 0, Duration::from_secs(5));
    events.query(event, options, |request| async move {
        tokio::task::spawn_blocking(move || {
            suggestions(request.paths.as_ref(), &request.term, request.provider, 5)
        })
        .await
        .map_err(|_| SchedulerError::Interrupted.into())
    })
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct LookupError(String);

impl From<SchedulerError> for LookupError {
    fn from(error: SchedulerError) -> Self {
        Self(error.to_string())
    }
}

#[derive(Clone)]
struct LookupRequest {
    paths: Option<DataRoot>,
    provider: Provider,
    query: Query,
}

#[derive(Clone)]
struct SuggestRequest {
    paths: Option<DataRoot>,
    provider: Provider,
    term: String,
}

impl EventPayload for SuggestRequest {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

impl EventPayload for LookupRequest {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Requested;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}
