use std::any::type_name;
use std::fmt;
use std::num::NonZeroU16;
use std::time::SystemTime;

use uuid::Uuid;

/// Routing and lifecycle classification of a credential-free payload type.
pub trait EventPayload: Send + Sync + 'static {
    const CATEGORY: EventCategory;
    const PHASE: LifecyclePhase;
    const SCHEMA_VERSION: NonZeroU16;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventCategory {
    Boot,
    Account,
    Instance,
    Launch,
    Worker,
    Ui,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LifecyclePhase {
    Requested,
    Started,
    Progress,
    Completed,
    Failed,
    Cancelled,
    Observed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EventKind {
    pub category: EventCategory,
    pub phase: LifecyclePhase,
    pub payload_type: &'static str,
}

/// Identity of a publication, preserved across retries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EventId(Uuid);

impl EventId {
    pub(crate) fn generate() -> Self {
        Self(Uuid::new_v4())
    }
}

/// Exact routing keys with opaque identifiers for entities within a scope kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventScope {
    Device(Uuid),
    Root(Uuid),
    Launcher(Uuid),
    Instance(Uuid),
    Installation(Uuid),
    Launch(Uuid),
    Worker(Uuid),
    Ui(Uuid),
    System,
}

impl EventScope {
    pub const fn kind(self) -> ScopeKind {
        match self {
            Self::Device(_) => ScopeKind::Device,
            Self::Root(_) => ScopeKind::Root,
            Self::Launcher(_) => ScopeKind::Launcher,
            Self::Instance(_) => ScopeKind::Instance,
            Self::Installation(_) => ScopeKind::Installation,
            Self::Launch(_) => ScopeKind::Launch,
            Self::Worker(_) => ScopeKind::Worker,
            Self::Ui(_) => ScopeKind::Ui,
            Self::System => ScopeKind::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScopeKind {
    Device,
    Root,
    Launcher,
    Instance,
    Installation,
    Launch,
    Worker,
    Ui,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeFilter {
    Any,
    Kind(ScopeKind),
    Exact(EventScope),
}

impl ScopeFilter {
    pub fn matches(self, scope: EventScope) -> bool {
        self.overlaps(Self::Exact(scope))
    }

    pub(crate) fn overlaps(self, other: Self) -> bool {
        match (self, other) {
            (Self::Any, _) | (_, Self::Any) => true,
            (Self::Kind(left), Self::Kind(right)) => left == right,
            (Self::Kind(kind), Self::Exact(scope)) | (Self::Exact(scope), Self::Kind(kind)) => {
                kind == scope.kind()
            }
            (Self::Exact(left), Self::Exact(right)) => left == right,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventOrigin {
    User,
    Automation,
    System,
}

/// Credential-free header shared by delivery receipts and diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventMetadata {
    pub id: EventId,
    pub kind: EventKind,
    pub schema_version: NonZeroU16,
    pub occurred_at: SystemTime,
    pub scope: EventScope,
    pub correlation_id: EventId,
    pub causation_id: Option<EventId>,
    pub origin: EventOrigin,
}

#[derive(Clone)]
pub struct EventEnvelope<E> {
    metadata: EventMetadata,
    payload: E,
}

impl<E: EventPayload> EventEnvelope<E> {
    /// Starts a new correlation chain.
    pub fn new(scope: EventScope, origin: EventOrigin, payload: E) -> Self {
        Self::build(scope, origin, payload, None)
    }

    /// A new event in the cause's correlation chain.
    pub fn caused_by(
        scope: EventScope,
        origin: EventOrigin,
        payload: E,
        cause: &EventMetadata,
    ) -> Self {
        Self::build(scope, origin, payload, Some(cause))
    }

    fn build(
        scope: EventScope,
        origin: EventOrigin,
        payload: E,
        cause: Option<&EventMetadata>,
    ) -> Self {
        Self::with_id(EventId::generate(), scope, origin, payload, cause)
    }

    pub(crate) fn with_id(
        id: EventId,
        scope: EventScope,
        origin: EventOrigin,
        payload: E,
        cause: Option<&EventMetadata>,
    ) -> Self {
        Self {
            metadata: EventMetadata {
                id,
                kind: EventKind {
                    category: E::CATEGORY,
                    phase: E::PHASE,
                    payload_type: type_name::<E>(),
                },
                schema_version: E::SCHEMA_VERSION,
                occurred_at: SystemTime::now(),
                scope,
                correlation_id: cause.map_or(id, |event| event.correlation_id),
                causation_id: cause.map(|event| event.id),
                origin,
            },
            payload,
        }
    }

    pub const fn metadata(&self) -> &EventMetadata {
        &self.metadata
    }

    pub const fn payload(&self) -> &E {
        &self.payload
    }
}

impl<E> fmt::Debug for EventEnvelope<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EventEnvelope")
            .field("metadata", &self.metadata)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/event/src/contract.rs"]
mod tests;
