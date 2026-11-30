use std::any::{Any, TypeId};
use std::future::Future;
use std::num::NonZeroU8;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use futures::future::BoxFuture;

use crate::contract::{EventEnvelope, EventMetadata, EventPayload};
use crate::diagnostics::{
    CallbackObservation, CallbackObserver, CallbackStage, DispatchOutcome, FailureKind,
};

/// Error classification for dispatch diagnostics and retry policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackError {
    Retryable,
    Permanent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryAttempt {
    pub number: NonZeroU8,
    pub limit: NonZeroU8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreOutcome {
    Continue,
    Veto,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandlerOutcome {
    Continue,
    StopPropagation,
}

/// Handles one typed event and receives the attempt number for safe retries.
pub trait EventHandler<E: EventPayload>: Send + Sync + 'static {
    fn handle(
        &self,
        event: &EventEnvelope<E>,
        attempt: DeliveryAttempt,
    ) -> impl Future<Output = Result<HandlerOutcome, CallbackError>> + Send;
}

/// Decides whether dispatch may proceed.
pub trait PreHook<E: EventPayload>: Send + Sync + 'static {
    fn before(
        &self,
        event: &EventEnvelope<E>,
    ) -> impl Future<Output = Result<PreOutcome, CallbackError>> + Send;
}

/// Observes the pre-hook decision and handler outcome.
pub trait PostHook<E: EventPayload>: Send + Sync + 'static {
    fn after(
        &self,
        event: &EventEnvelope<E>,
        outcome: DispatchOutcome,
    ) -> impl Future<Output = Result<(), CallbackError>> + Send;
}

/// A source-level callback label, priority and per-attempt timeout.
#[derive(Debug, Clone, Copy)]
pub struct CallbackOptions {
    pub id: &'static str,
    pub priority: i16,
    pub timeout: Duration,
}

impl CallbackOptions {
    pub const fn new(id: &'static str, priority: i16, timeout: Duration) -> Self {
        Self {
            id,
            priority,
            timeout,
        }
    }
}

pub(crate) type ErasedEnvelope = dyn Any + Send + Sync;

type Invoke<Context, Output> = Box<
    dyn for<'a> Fn(&'a ErasedEnvelope, Context) -> BoxFuture<'a, Result<Output, CallbackError>>
        + Send
        + Sync,
>;

enum Callback {
    Pre(Invoke<(), PreOutcome>),
    Handler(Invoke<DeliveryAttempt, HandlerOutcome>),
    Post(Invoke<DispatchOutcome, ()>),
}

impl Callback {
    fn stage(&self) -> CallbackStage {
        match self {
            Self::Pre(_) => CallbackStage::Pre,
            Self::Handler(_) => CallbackStage::Handler,
            Self::Post(_) => CallbackStage::Post,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct RegistrationKey {
    pub(crate) event: TypeId,
    pub(crate) stage: CallbackStage,
    pub(crate) id: &'static str,
}

/// Type-checked callback ready for scoped runtime registration.
pub struct Registration {
    event: TypeId,
    options: CallbackOptions,
    callback: Callback,
    observer: Option<Arc<dyn CallbackObserver>>,
}

impl Registration {
    pub fn handler<E: EventPayload>(
        options: CallbackOptions,
        handler: impl EventHandler<E>,
    ) -> Self {
        Self::new::<E>(options, handler_callback(handler))
    }

    pub fn pre_hook<E: EventPayload>(options: CallbackOptions, hook: impl PreHook<E>) -> Self {
        Self::new::<E>(options, pre_callback(hook))
    }

    pub fn post_hook<E: EventPayload>(options: CallbackOptions, hook: impl PostHook<E>) -> Self {
        Self::new::<E>(options, post_callback(hook))
    }

    fn new<E: EventPayload>(options: CallbackOptions, callback: Callback) -> Self {
        Self {
            event: TypeId::of::<EventEnvelope<E>>(),
            options,
            callback,
            observer: None,
        }
    }

    /// Decorates this callback with per-attempt timing and outcome reporting.
    pub fn with_observer(mut self, observer: Arc<dyn CallbackObserver>) -> Self {
        self.observer = Some(observer);
        self
    }

    pub(crate) fn key(&self) -> RegistrationKey {
        RegistrationKey {
            event: self.event,
            stage: self.callback.stage(),
            id: self.options.id,
        }
    }

    pub(crate) const fn options(&self) -> CallbackOptions {
        self.options
    }

    /// Reports that this callback is about to run. A panicking observer is
    /// isolated and cannot change the dispatch result.
    pub(crate) fn notify_started(&self, metadata: EventMetadata) {
        let Some(observer) = &self.observer else {
            return;
        };
        let key = self.key();
        let _ = catch_unwind(AssertUnwindSafe(|| {
            observer.started(metadata, key.stage, key.id);
        }));
    }

    /// Reports the bounded result of one attempt to this callback's observer.
    pub(crate) fn notify_finished(
        &self,
        metadata: EventMetadata,
        observation: CallbackObservation,
    ) {
        let Some(observer) = &self.observer else {
            return;
        };
        let key = self.key();
        let _ = catch_unwind(AssertUnwindSafe(|| {
            observer.finished(metadata, key.stage, key.id, observation);
        }));
    }

    pub(crate) async fn run_pre(&self, event: &ErasedEnvelope) -> Result<PreOutcome, FailureKind> {
        let Callback::Pre(hook) = &self.callback else {
            unreachable!("pre-hook stage");
        };
        invoke(self.options.timeout, hook(event, ())).await
    }

    pub(crate) async fn run_handler(
        &self,
        event: &ErasedEnvelope,
        attempt: DeliveryAttempt,
    ) -> Result<HandlerOutcome, FailureKind> {
        let Callback::Handler(handler) = &self.callback else {
            unreachable!("handler stage");
        };
        invoke(self.options.timeout, handler(event, attempt)).await
    }

    pub(crate) async fn run_post(
        &self,
        event: &ErasedEnvelope,
        outcome: DispatchOutcome,
    ) -> Result<(), FailureKind> {
        let Callback::Post(hook) = &self.callback else {
            unreachable!("post-hook stage");
        };
        invoke(self.options.timeout, hook(event, outcome)).await
    }
}

async fn invoke<O>(
    timeout: Duration,
    call: impl Future<Output = Result<O, CallbackError>>,
) -> Result<O, FailureKind> {
    // The typed adapter invokes user code only when polled, including synchronous handlers.
    let result = AssertUnwindSafe(async { tokio::time::timeout(timeout, call).await })
        .catch_unwind()
        .await;
    match result {
        Ok(Ok(Ok(value))) => Ok(value),
        Ok(Ok(Err(CallbackError::Retryable))) => Err(FailureKind::Retryable),
        Ok(Ok(Err(CallbackError::Permanent))) => Err(FailureKind::Permanent),
        Ok(Err(_)) => Err(FailureKind::TimedOut),
        Err(_) => Err(FailureKind::Panicked),
    }
}

fn handler_callback<E: EventPayload>(handler: impl EventHandler<E>) -> Callback {
    let handler = Arc::new(handler);
    Callback::Handler(Box::new(move |event, attempt| {
        let handler = Arc::clone(&handler);
        Box::pin(async move { handler.handle(typed_event::<E>(event), attempt).await })
    }))
}

fn pre_callback<E: EventPayload>(hook: impl PreHook<E>) -> Callback {
    let hook = Arc::new(hook);
    Callback::Pre(Box::new(move |event, ()| {
        let hook = Arc::clone(&hook);
        Box::pin(async move { hook.before(typed_event::<E>(event)).await })
    }))
}

fn post_callback<E: EventPayload>(hook: impl PostHook<E>) -> Callback {
    let hook = Arc::new(hook);
    Callback::Post(Box::new(move |event, outcome| {
        let hook = Arc::clone(&hook);
        Box::pin(async move { hook.after(typed_event::<E>(event), outcome).await })
    }))
}

fn typed_event<E: EventPayload>(event: &ErasedEnvelope) -> &EventEnvelope<E> {
    event.downcast_ref().expect("matching envelope type")
}
