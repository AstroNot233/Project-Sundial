use std::fmt;
use std::num::{NonZeroU8, NonZeroUsize};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::runtime::Handle;
use tokio::sync::{Notify, oneshot};

use crate::contract::{EventEnvelope, EventPayload, EventScope};
use crate::diagnostics::{
    DiagnosticSender, Diagnostics, DispatchReport, PublishRejection, Trace, TraceOutcome,
    TraceRecord,
};
use crate::dispatch::Job;
use crate::queue::Queue;
use crate::registration::Registration;
use crate::registry::{RegistrationError, Registry, ScopedRegistration};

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
    #[error("invalid event inventory: {0}")]
    Inventory(#[from] RegistrationError),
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
}

/// Dispatch handle using the Tokio runtime that created it.
#[derive(Clone)]
pub struct EventBus {
    runtime: Handle,
    shared: Arc<Shared>,
}

impl EventBus {
    /// Starts with the callbacks linked through the compile-time inventory.
    pub fn new(config: BusConfig) -> Result<Self, StartError> {
        Self::start(config, None)
    }

    /// Provides live failure diagnostics while retaining the usual recent trace.
    pub fn with_diagnostics(config: BusConfig) -> Result<(Self, Diagnostics), StartError> {
        let (sender, diagnostics) = DiagnosticSender::new(config.trace_capacity.get());
        let bus = Self::start(config, Some(sender))?;
        Ok((bus, diagnostics))
    }

    fn start(config: BusConfig, diagnostics: Option<DiagnosticSender>) -> Result<Self, StartError> {
        let runtime = Handle::try_current().map_err(|_| StartError::NoRuntime)?;
        let registry = Registry::from_inventory()?;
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
                drained: Notify::new(),
            }),
        })
    }

    pub fn register(
        &self,
        scope: EventScope,
        registration: Registration,
    ) -> Result<ScopedRegistration, RegistrationError> {
        Registry::register(&self.shared.registry, scope, registration)
    }

    /// Admits an event without waiting for queue capacity or callback results.
    pub fn try_publish<E: EventPayload>(
        &self,
        event: EventEnvelope<E>,
    ) -> Result<Delivery, PublishError<E>> {
        self.admit(event, false)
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
            self.shared
                .trace
                .record(metadata, TraceOutcome::Rejected(reason));
            return Err(PublishError {
                reason,
                event: Box::new(event),
            });
        }
        let (sender, receipt) = oneshot::channel();
        let start_runner = queue.push(Job::new(event, sender));
        if final_event {
            queue.close();
        }
        drop(queue);
        if start_runner {
            let runner = Runner {
                shared: Arc::clone(&self.shared),
                scope: Some(metadata.scope),
            };
            drop(self.runtime.spawn(runner.run()));
        }
        Ok(Delivery(receipt))
    }

    pub fn trace(&self) -> Vec<TraceRecord> {
        self.shared.trace.snapshot()
    }

    /// Stops admission immediately. Admitted events continue draining.
    pub fn close(&self) {
        self.shared.queue().close();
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
    drained: Notify,
}

impl Shared {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().expect("event queue mutex")
    }

    async fn dispatch(&self, job: Job) {
        let metadata = job.metadata();
        let callbacks = self
            .registry
            .lock()
            .expect("registry mutex")
            .matching(job.event_type(), metadata.scope);
        let report = job.dispatch(&self.trace, self.attempts, &callbacks).await;
        self.trace
            .record(metadata, TraceOutcome::Dispatched(report));
        self.queue().complete(metadata);
        job.finish(report);
    }
}

struct Runner {
    shared: Arc<Shared>,
    scope: Option<EventScope>,
}

impl Runner {
    async fn run(mut self) {
        while let Some(job) = self.next() {
            self.shared.dispatch(job).await;
            tokio::task::consume_budget().await;
        }
    }

    fn next(&mut self) -> Option<Job> {
        let scope = self.scope.expect("running scope");
        let mut queue = self.shared.queue();
        let next = queue.next(scope);
        let notify = if next.is_none() {
            self.scope = None;
            queue.drained()
        } else {
            false
        };
        drop(queue);
        if notify {
            self.shared.drained.notify_waiters();
        }
        next
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        let Some(scope) = self.scope else { return };
        let interrupted = self.shared.queue().interrupt(scope);
        for event in interrupted.events() {
            self.shared.trace.record(event, TraceOutcome::Interrupted);
        }
        drop(interrupted);
        let retired = self.next();
        debug_assert!(retired.is_none(), "interrupted lane is empty");
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/event/src/bus.rs"]
mod tests;
