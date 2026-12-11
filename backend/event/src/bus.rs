use std::fmt;
use std::num::{NonZeroU8, NonZeroUsize};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::runtime::Handle;
use tokio::sync::{Notify, oneshot};

use crate::contract::{
    EventEnvelope, EventId, EventMetadata, EventOrigin, EventPayload, EventScope,
};
use crate::diagnostics::{
    BusObserver, DiagnosticSender, Diagnostics, DispatchReport, PublishRejection, Trace,
    TraceOutcome, TraceRecord,
};
use crate::dispatch::{Interruption, Job};
use crate::queue::Queue;
use crate::registration::Registration;
use crate::registry::{RegistrationError, Registry, ScopedRegistration};

mod observe;

#[derive(Debug, Clone, Copy)]
pub struct BusConfig {
    active_scopes: NonZeroUsize,
    queued_per_scope: NonZeroUsize,
    trace_capacity: NonZeroUsize,
    deduplication_window: NonZeroUsize,
    handler_attempts: NonZeroU8,
}

impl BusConfig {
    pub const fn new(
        active_scopes: NonZeroUsize,
        queued_per_scope: NonZeroUsize,
        trace_capacity: NonZeroUsize,
        deduplication_window: NonZeroUsize,
        handler_attempts: NonZeroU8,
    ) -> Self {
        Self {
            active_scopes,
            queued_per_scope,
            trace_capacity,
            deduplication_window,
            handler_attempts,
        }
    }
}

impl Default for BusConfig {
    fn default() -> Self {
        Self::new(
            NonZeroUsize::new(32).unwrap(),
            NonZeroUsize::new(64).unwrap(),
            NonZeroUsize::new(1_024).unwrap(),
            NonZeroUsize::new(4_096).unwrap(),
            NonZeroU8::new(3).unwrap(),
        )
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("starting the bus requires a Tokio runtime with time enabled")]
    NoRuntime,
}

/// A rejected publication retains the original envelope and its identity.
pub struct PublishError<E> {
    reason: PublishRejection,
    event: Box<EventEnvelope<E>>,
}

impl<E> PublishError<E> {
    pub const fn reason(&self) -> PublishRejection {
        self.reason
    }

    pub fn into_event(self) -> EventEnvelope<E> {
        *self.event
    }
}

impl<E> fmt::Debug for PublishError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PublishError")
            .field("reason", &self.reason)
            .field("event", &self.event)
            .finish()
    }
}

impl<E> fmt::Display for PublishError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.reason.fmt(formatter)
    }
}

impl<E> std::error::Error for PublishError<E> {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the event runner stopped before reporting delivery")]
pub struct DeliveryInterrupted;

/// Receipt for one admitted event. Dropping it leaves dispatch running.
#[derive(Debug)]
pub struct Delivery(oneshot::Receiver<DispatchReport>);

impl Delivery {
    pub async fn wait(self) -> Result<DispatchReport, DeliveryInterrupted> {
        self.0.await.map_err(|_| DeliveryInterrupted)
    }

    /// A receipt for an event that was never dispatched.
    pub fn interrupted() -> Self {
        let (_, receiver) = oneshot::channel();
        Self(receiver)
    }
}

/// Admission failure before the caller starts its mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReserveError {
    #[error("the event bus is closing")]
    Closed,
    #[error("timed out waiting for event queue capacity")]
    TimedOut,
}

/// One bounded slot held until the caller publishes its commit or drops the slot.
pub struct Reservation {
    bus: EventBus,
    scope: Option<EventScope>,
    id: EventId,
}

impl Reservation {
    pub const fn id(&self) -> EventId {
        self.id
    }

    /// Binds the final payload to the identity reserved before the operation.
    pub fn envelope<E: EventPayload>(
        &self,
        origin: EventOrigin,
        payload: E,
        cause: Option<&EventMetadata>,
    ) -> EventEnvelope<E> {
        EventEnvelope::with_id(
            self.id,
            self.scope.expect("live event reservation"),
            origin,
            payload,
            cause,
        )
    }

    /// Outstanding slots can publish during a normal shutdown drain.
    pub fn publish<E: EventPayload>(
        mut self,
        event: EventEnvelope<E>,
        interrupted: fn(&EventMetadata),
    ) -> Result<Delivery, PublishError<E>> {
        let scope = self.scope.expect("live event reservation");
        let metadata = *event.metadata();
        let mut queue = self.bus.shared.queue();
        if metadata.id != self.id {
            return Err(self
                .bus
                .reject(PublishRejection::ReservationIdentity, event));
        }
        if let Err(reason) = queue.check_reserved(scope, metadata) {
            return Err(self.bus.reject(reason, event));
        }
        let (sender, receipt) = oneshot::channel();
        let reliable = Interruption::new(metadata, interrupted);
        let start = queue.push(Job::new(event, sender, reliable));
        let stats = queue.stats();
        queue.release(scope);
        self.scope = None;
        drop(queue);
        self.bus
            .shared
            .notify(|observer| observer.admitted(metadata, stats));
        self.bus.start_runner(scope, start);
        Ok(Delivery(receipt))
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if let Some(scope) = self.scope.take() {
            self.bus.shared.queue().release(scope);
            self.bus.shared.queue_changed();
        }
    }
}

/// Dispatch handle using the Tokio runtime that created it.
#[derive(Clone)]
pub struct EventBus {
    runtime: Handle,
    shared: Arc<Shared>,
}

impl EventBus {
    /// Starts an empty registry; callbacks register at runtime.
    pub fn new(config: BusConfig) -> Result<Self, StartError> {
        Self::start(config, None, None)
    }

    /// Provides live failure diagnostics while retaining the usual recent trace.
    pub fn with_diagnostics(config: BusConfig) -> Result<(Self, Diagnostics), StartError> {
        Self::with_diagnostics_and_observer(config, None)
    }

    /// Provides diagnostics and a bus-level observer for metrics and hooks.
    pub fn with_diagnostics_and_observer(
        config: BusConfig,
        observer: Option<Arc<dyn BusObserver>>,
    ) -> Result<(Self, Diagnostics), StartError> {
        let (sender, diagnostics) = DiagnosticSender::new(config.trace_capacity.get());
        let bus = Self::start(config, Some(sender), observer)?;
        Ok((bus, diagnostics))
    }

    fn start(
        config: BusConfig,
        diagnostics: Option<DiagnosticSender>,
        observer: Option<Arc<dyn BusObserver>>,
    ) -> Result<Self, StartError> {
        let runtime = Handle::try_current().map_err(|_| StartError::NoRuntime)?;
        let registry = Registry::default();
        Ok(Self {
            runtime,
            shared: Arc::new(Shared {
                registry: Arc::new(Mutex::new(registry)),
                queue: Mutex::new(Queue::new(
                    config.active_scopes.get(),
                    config.queued_per_scope.get(),
                    config.deduplication_window.get(),
                )),
                trace: Trace::new(config.trace_capacity.get(), diagnostics),
                attempts: config.handler_attempts,
                capacity: Condvar::new(),
                drained: Notify::new(),
                observer,
            }),
        })
    }

    pub fn register(
        &self,
        scope: EventScope,
        registration: Registration,
    ) -> Result<ScopedRegistration, RegistrationError> {
        Registry::register(&self.shared.registry, scope, None, registration)
    }

    /// Registers a callback for one reserved event identity in an exact scope.
    pub fn register_event(
        &self,
        scope: EventScope,
        event: EventId,
        registration: Registration,
    ) -> Result<ScopedRegistration, RegistrationError> {
        Registry::register(&self.shared.registry, scope, Some(event), registration)
    }

    /// Admits an event without waiting for queue capacity or callback results.
    pub fn try_publish<E: EventPayload>(
        &self,
        event: EventEnvelope<E>,
    ) -> Result<Delivery, PublishError<E>> {
        self.admit(event, false)
    }

    /// Waits for capacity on a producer thread before any durable side effect.
    pub fn reserve(
        &self,
        scope: EventScope,
        timeout: Duration,
    ) -> Result<Reservation, ReserveError> {
        let [slot] = self.reserve_slots(scope, timeout)?;
        Ok(slot)
    }

    /// Acquires both slots atomically for a write and its possible follow-up.
    pub fn reserve_pair(
        &self,
        scope: EventScope,
        timeout: Duration,
    ) -> Result<[Reservation; 2], ReserveError> {
        self.reserve_slots(scope, timeout)
    }

    fn reserve_slots<const COUNT: usize>(
        &self,
        scope: EventScope,
        timeout: Duration,
    ) -> Result<[Reservation; COUNT], ReserveError> {
        let started = Instant::now();
        let mut queue = self.shared.queue();
        loop {
            match queue.reserve(scope, COUNT) {
                Ok(()) => break,
                Err(PublishRejection::Closed) => return Err(ReserveError::Closed),
                Err(_) if started.elapsed() >= timeout => return Err(ReserveError::TimedOut),
                Err(_) => (),
            }
            let remaining = timeout.saturating_sub(started.elapsed());
            (queue, _) = self
                .shared
                .capacity
                .wait_timeout(queue, remaining)
                .expect("event queue");
        }
        Ok(std::array::from_fn(|_| Reservation {
            bus: self.clone(),
            scope: Some(scope),
            id: EventId::generate(),
        }))
    }

    /// Admits one final event and closes admission atomically.
    ///
    /// The shutdown notification has a reserved slot even at normal capacity.
    /// Already admitted events keep their places in their scope queues.
    pub fn close_with<E: EventPayload>(
        &self,
        event: EventEnvelope<E>,
    ) -> Result<Delivery, PublishError<E>> {
        self.admit(event, true)
    }

    fn admit<E: EventPayload>(
        &self,
        event: EventEnvelope<E>,
        final_event: bool,
    ) -> Result<Delivery, PublishError<E>> {
        let metadata = *event.metadata();
        let mut queue = self.shared.queue();
        let eligibility = if final_event {
            queue.check_id(metadata)
        } else {
            queue.check(metadata)
        };
        if let Err(reason) = eligibility {
            return Err(self.reject(reason, event));
        }
        let (sender, receipt) = oneshot::channel();
        let start_runner = queue.push(Job::new(event, sender, Interruption::default()));
        let stats = queue.stats();
        if final_event {
            queue.close();
        }
        drop(queue);
        self.shared
            .notify(|observer| observer.admitted(metadata, stats));
        if final_event {
            self.shared.capacity.notify_all();
        }
        self.start_runner(metadata.scope, start_runner);
        Ok(Delivery(receipt))
    }

    fn reject<E: EventPayload>(
        &self,
        reason: PublishRejection,
        event: EventEnvelope<E>,
    ) -> PublishError<E> {
        self.shared
            .trace
            .record(*event.metadata(), TraceOutcome::Rejected(reason));
        let metadata = *event.metadata();
        self.shared
            .notify(|observer| observer.rejected(metadata, reason));
        PublishError {
            reason,
            event: Box::new(event),
        }
    }

    fn start_runner(&self, scope: EventScope, start: bool) {
        if start {
            let runner = Runner {
                shared: Arc::clone(&self.shared),
                scope: Some(scope),
            };
            drop(self.runtime.spawn(runner.run()));
        }
    }

    pub fn trace(&self) -> Vec<TraceRecord> {
        self.shared.trace.snapshot()
    }

    /// Stops admission immediately. Admitted events continue draining.
    pub fn close(&self) {
        self.shared.queue().close();
        self.shared.queue_changed();
    }

    /// Closes admission and waits for every active scope to drain.
    pub async fn shutdown(&self) {
        self.close();
        // Observe notifications before checking the queue for a retired last lane.
        let mut notified = self.shared.drained.notified();
        while !self.shared.queue().drained() {
            notified.await;
            notified = self.shared.drained.notified();
        }
        self.shared.trace.finish_diagnostics();
    }
}

struct Shared {
    registry: Arc<Mutex<Registry>>,
    queue: Mutex<Queue>,
    trace: Trace,
    attempts: NonZeroU8,
    capacity: Condvar,
    drained: Notify,
    observer: Option<Arc<dyn BusObserver>>,
}

impl Shared {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().expect("event queue mutex")
    }

    fn queue_changed(&self) {
        self.capacity.notify_all();
        self.drained.notify_waiters();
    }

    fn notify(&self, notify: impl FnOnce(&dyn BusObserver)) {
        let Some(observer) = &self.observer else {
            return;
        };
        let _ = catch_unwind(AssertUnwindSafe(|| notify(observer.as_ref())));
    }
}

struct Runner {
    shared: Arc<Shared>,
    scope: Option<EventScope>,
}

impl Runner {
    async fn run(mut self) {
        while let Some(job) = self.next() {
            self.shared.dispatch_observed(job).await;
            tokio::task::consume_budget().await;
        }
    }

    fn next(&mut self) -> Option<Job> {
        let scope = self.scope.expect("running scope");
        let mut queue = self.shared.queue();
        let next = queue.next(scope);
        if next.is_none() {
            self.scope = None;
        }
        drop(queue);
        self.shared.queue_changed();
        next
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        let Some(scope) = self.scope else { return };
        let interrupted = self.shared.queue().interrupt(scope);
        for event in interrupted.events() {
            self.shared.trace.record(event, TraceOutcome::Interrupted);
            self.shared.notify(|observer| observer.interrupted(event));
        }
        drop(interrupted);
        let retired = self.next();
        debug_assert!(retired.is_none(), "interrupted lane is empty");
    }
}

#[cfg(test)]
#[path = "../../../tests/backend/event/src/bus.rs"]
mod tests;
