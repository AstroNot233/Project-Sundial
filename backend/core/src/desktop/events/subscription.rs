use std::num::NonZeroU64;
use std::sync::Arc;
use std::time::Duration;

use axlauncher_event::{
    CallbackError, CallbackObserver, CallbackOptions, DispatchOutcome, EventEnvelope,
    EventMetadata, PostHook, Registration, RegistrationError, ScopedRegistration,
};
use axlauncher_observability::{Metrics, metric};

use super::{DesktopEvents, EventId, EventPayload, EventScope, delivery_gap};

/// A desktop event projection without construction or publication operations.
#[derive(Clone)]
pub struct EventView<E>(EventEnvelope<E>);

impl<E: EventPayload> std::fmt::Debug for EventView<E> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EventView")
            .field("metadata", self.metadata())
            .finish_non_exhaustive()
    }
}

impl<E> From<EventEnvelope<E>> for EventView<E> {
    fn from(event: EventEnvelope<E>) -> Self {
        Self(event)
    }
}

impl<E: EventPayload> EventView<E> {
    pub fn scope(&self) -> EventScope {
        self.0.metadata().scope
    }

    pub fn id(&self) -> EventId {
        self.0.metadata().id
    }

    pub fn state_version(&self) -> Option<NonZeroU64> {
        self.0.metadata().state_version
    }

    pub fn metadata(&self) -> &EventMetadata {
        self.0.metadata()
    }

    pub fn payload(&self) -> &E {
        self.0.payload()
    }
}

/// Dropping the handle unbinds one desktop consumer.
pub struct ScopedSubscription {
    _registration: ScopedRegistration,
}

/// Result of projecting one sample into a desktop consumer's mailbox.
pub enum UiDelivery {
    Skipped,
    Delivered,
    Latest,
    Closed,
    Full,
}

const CALLBACK_TIMEOUT: Duration = Duration::from_secs(1);

impl DesktopEvents {
    /// A registration belongs to one exact scope.
    pub fn register(
        &self,
        scope: EventScope,
        registration: Registration,
    ) -> Result<ScopedRegistration, RegistrationError> {
        self.bus.register(scope, self.instrument(registration))
    }

    /// A callback for one reserved event in the shared system scope.
    pub fn register_event(
        &self,
        event: EventId,
        registration: Registration,
    ) -> Result<ScopedRegistration, RegistrationError> {
        self.bus
            .register_event(EventScope::System, event, self.instrument(registration))
    }

    fn instrument(&self, registration: Registration) -> Registration {
        let observer: Arc<dyn CallbackObserver> = self.instrumentation.clone();
        registration.with_observer(observer)
    }

    /// Observes a payload in one exact scope, after backend dispatch.
    pub fn subscribe<E: EventPayload + Clone>(
        &self,
        scope: EventScope,
        label: &'static str,
        receive: impl Fn(EventView<E>) -> UiDelivery + Send + Sync + 'static,
    ) -> Result<ScopedSubscription, RegistrationError> {
        let registration = self.register(scope, observe(label, receive))?;
        Ok(ScopedSubscription {
            _registration: registration,
        })
    }

    /// Observes the terminal from one system-scope reservation.
    pub fn subscribe_terminal<E: EventPayload + Clone>(
        &self,
        event: EventId,
        label: &'static str,
        receive: impl Fn(EventView<E>) -> UiDelivery + Send + Sync + 'static,
    ) -> Result<ScopedSubscription, RegistrationError> {
        let registration = self.register_event(event, observe(label, receive))?;
        Ok(ScopedSubscription {
            _registration: registration,
        })
    }
}

fn observe<E: EventPayload + Clone, F>(label: &'static str, receive: F) -> Registration
where
    F: Fn(EventView<E>) -> UiDelivery + Send + Sync + 'static,
{
    Registration::post_hook(
        CallbackOptions::new(label, 0, CALLBACK_TIMEOUT),
        DesktopObserver(receive),
    )
}

struct DesktopObserver<F>(F);

impl<E: EventPayload + Clone, F> PostHook<E> for DesktopObserver<F>
where
    F: Fn(EventView<E>) -> UiDelivery + Send + Sync + 'static,
{
    async fn after(
        &self,
        event: &EventEnvelope<E>,
        _: DispatchOutcome,
    ) -> Result<(), CallbackError> {
        let metrics = Metrics::global();
        match (self.0)(EventView(event.clone())) {
            UiDelivery::Skipped => {}
            UiDelivery::Delivered => metrics.counter(metric::UI_EVENTS_DELIVERED).inc(),
            UiDelivery::Latest => metrics.counter(metric::UI_EVENTS_COALESCED).inc(),
            UiDelivery::Closed => metrics.counter(metric::UI_EVENTS_DROPPED).inc(),
            UiDelivery::Full => {
                metrics.counter(metric::UI_EVENTS_DROPPED).inc();
                delivery_gap(
                    event.metadata(),
                    "the desktop view could not keep up with committed changes",
                );
            }
        }
        Ok(())
    }
}
