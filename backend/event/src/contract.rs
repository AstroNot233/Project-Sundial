use std::any::type_name;
use std::fmt;
use std::num::{NonZeroU16, NonZeroU64};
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

impl EventCategory {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Boot => "Boot",
            Self::Account => "Account",
            Self::Instance => "Instance",
            Self::Launch => "Launch",
            Self::Worker => "Worker",
            Self::Ui => "Ui",
            Self::System => "System",
        }
    }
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

impl LifecyclePhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "Requested",
            Self::Started => "Started",
            Self::Progress => "Progress",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
            Self::Observed => "Observed",
        }
    }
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

    pub const fn as_uuid(self) -> Uuid {
        self.0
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
    Downloads,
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
            Self::Downloads => ScopeKind::Downloads,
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
    Downloads,
    System,
}

impl ScopeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Device => "Device",
            Self::Root => "Root",
            Self::Launcher => "Launcher",
            Self::Instance => "Instance",
            Self::Installation => "Installation",
            Self::Launch => "Launch",
            Self::Worker => "Worker",
            Self::Ui => "Ui",
            Self::Downloads => "Downloads",
            Self::System => "System",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventOrigin {
    User,
    Automation,
    System,
}

/// Correlation identity carried by an event and every event it causes.
///
/// The event bus owns this value; consumers may copy it into worker frames and
/// spans but must not put payload data in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TraceContext {
    pub trace_id: Uuid,
    pub span_id: u64,
    pub parent_span_id: Option<u64>,
}

impl TraceContext {
    fn root(event: EventId) -> Self {
        Self {
            trace_id: event.as_uuid(),
            span_id: next_span_id(),
            parent_span_id: None,
        }
    }

    fn child(self) -> Self {
        Self {
            trace_id: self.trace_id,
            span_id: next_span_id(),
            parent_span_id: Some(self.span_id),
        }
    }
}

/// Credential-free header shared by delivery receipts and diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventMetadata {
    pub id: EventId,
    pub kind: EventKind,
    pub schema_version: NonZeroU16,
    /// The committed state represented by this event in its scope, when applicable.
    pub state_version: Option<NonZeroU64>,
    pub occurred_at: SystemTime,
    pub scope: EventScope,
    pub correlation_id: EventId,
    pub causation_id: Option<EventId>,
    pub origin: EventOrigin,
    pub trace: TraceContext,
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

    /// Attaches a committed state version supplied by the publisher.
    pub const fn with_state_version(mut self, version: NonZeroU64) -> Self {
        self.metadata.state_version = Some(version);
        self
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
        let trace = cause.map_or_else(|| TraceContext::root(id), |event| event.trace.child());
        Self {
            metadata: EventMetadata {
                id,
                kind: EventKind {
                    category: E::CATEGORY,
                    phase: E::PHASE,
                    payload_type: type_name::<E>(),
                },
                schema_version: E::SCHEMA_VERSION,
                state_version: None,
                occurred_at: SystemTime::now(),
                scope,
                correlation_id: cause.map_or(id, |event| event.correlation_id),
                causation_id: cause.map(|event| event.id),
                origin,
                trace,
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

fn next_span_id() -> u64 {
    (Uuid::new_v4().as_u128() as u64).max(1)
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
#[path = "../../../tests/backend/event/src/contract.rs"]
mod tests;
