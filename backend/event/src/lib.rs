#![forbid(unsafe_code)]

//! Typed in-process event dispatch, lifecycle hooks and bounded diagnostics.

mod bus;
mod contract;
mod diagnostics;
mod dispatch;
mod queue;
mod registration;
mod registry;

pub use bus::{
    BusConfig, Delivery, DeliveryInterrupted, EventBus, PublishError, Reservation, ReserveError,
    StartError,
};
pub use contract::{
    EventCategory, EventEnvelope, EventId, EventKind, EventMetadata, EventOrigin, EventPayload,
    EventScope, LifecyclePhase, ScopeKind, TraceContext,
};
pub use diagnostics::{
    BusObserver, CallbackCompletion, CallbackFailure, CallbackObservation, CallbackObserver,
    CallbackStage, Diagnostics, DispatchOutcome, DispatchReport, EventDecision, FailureKind,
    PublishRejection, QueueStats, TraceOutcome, TraceRecord,
};
pub use registration::{
    CallbackError, CallbackOptions, DeliveryAttempt, EventHandler, HandlerOutcome, PostHook,
    PreHook, PreOutcome, Registration,
};
pub use registry::{RegistrationError, ScopedRegistration};
