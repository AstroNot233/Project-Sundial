// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axlauncher_scheduler::{
    CallbackOptions, EventEnvelope, EventId, EventMetadata, EventPayload, HandlerOutcome, Reply,
    SchedulerError,
};
use futures::FutureExt;

use crate::{Cancellation, CommandContext};

/// One backend module's single command entry point.
pub trait Handler<C: Command>: Send + Sync + 'static {
    fn handle<'work>(
        &'work self,
        command: &'work EventEnvelope<C>,
        context: CommandContext<C::Progress>,
        prepared: &'work mut Option<C::Prepared>,
    ) -> futures::future::BoxFuture<'work, Result<HandlerOutcome, C::Error>>;
}

/// A bounded diagnostic observation for one finalized command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchObservation {
    pub event_id: EventId,
    pub handlers: usize,
    pub stopped: bool,
    pub elapsed: Duration,
}

/// A typed backend command envelope.
pub trait Command: EventPayload {
    type Progress: Copy + Send + Sync + 'static;
    type Prepared: Send + 'static;
    type Output: Send + 'static;
    type Error: From<SchedulerError> + Send + 'static;
}

/// Core-owned reserve, commit and publication callbacks for one command kind.
pub trait Finalizer<C: Command>: Send + Sync + 'static {
    type Slots: Send + 'static;
    type Committed: Send + 'static;

    fn reserve(&self, command: &EventEnvelope<C>) -> Result<Self::Slots, C::Error>;

    fn progress(&self, _command: &EventMetadata, _progress: C::Progress) {}

    fn commit(
        &self,
        command: &EventEnvelope<C>,
        prepared: C::Prepared,
    ) -> futures::future::BoxFuture<'_, Result<Self::Committed, C::Error>>;

    fn publish(
        &self,
        slots: Self::Slots,
        command: &EventEnvelope<C>,
        outcome: Result<Self::Committed, C::Error>,
    ) -> (axlauncher_event::Delivery, Result<C::Output, C::Error>);

    fn observe(&self, observation: DispatchObservation);

    fn diverged(&self, command: &EventMetadata, reason: &str) -> !;
}

/// A handler plus its source label, explicit priority and deadline.
pub struct Link<C: Command> {
    options: CallbackOptions,
    handler: Arc<dyn Handler<C>>,
}

impl<C: Command> Clone for Link<C> {
    fn clone(&self) -> Self {
        Self {
            options: self.options,
            handler: Arc::clone(&self.handler),
        }
    }
}

/// A pipeline for one command type and finalizer.
pub struct Pipeline<C: Command, F: Finalizer<C>> {
    backend: crate::BackendScheduler,
    links: Arc<[Link<C>]>,
    finalizer: Arc<F>,
}

impl<C: Command, F: Finalizer<C>> Clone for Pipeline<C, F> {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            links: Arc::clone(&self.links),
            finalizer: Arc::clone(&self.finalizer),
        }
    }
}

impl<C: Command, F: Finalizer<C>> Pipeline<C, F> {
    pub fn builder(backend: &crate::BackendScheduler, finalizer: F) -> Builder<C, F> {
        Builder {
            backend: backend.clone(),
            links: Vec::new(),
            finalizer: Arc::new(finalizer),
        }
    }

    pub fn submit(&self, command: EventEnvelope<C>) -> Reply<C::Output, C::Error> {
        self.enqueue(command, Cancellation::default(), None)
            .unwrap_or_else(|error| Reply::ready(Err(error)))
    }

    /// Admits a cancellable command only if its reliable slots are available.
    pub fn submit_cancellable(
        &self,
        command: EventEnvelope<C>,
        cancellation: Cancellation,
    ) -> Reply<C::Output, C::Error> {
        self.try_submit_cancellable(command, cancellation)
            .unwrap_or_else(|error| Reply::ready(Err(error)))
    }

    /// Reports admission failures before a command enters the queue.
    pub fn try_submit_cancellable(
        &self,
        command: EventEnvelope<C>,
        cancellation: Cancellation,
    ) -> Result<Reply<C::Output, C::Error>, C::Error> {
        let slots = reserve_slot(&*self.finalizer, &command)?;
        self.enqueue(command, cancellation, Some(slots))
    }

    fn enqueue(
        &self,
        command: EventEnvelope<C>,
        cancellation: Cancellation,
        slots: Option<F::Slots>,
    ) -> Result<Reply<C::Output, C::Error>, C::Error> {
        let scope = command.metadata().scope;
        let id = command.metadata().id;
        let (sender, receiver) = futures::channel::oneshot::channel();
        let chain = Arc::new(Chain {
            links: Arc::clone(&self.links),
            finalizer: Arc::clone(&self.finalizer),
        });
        self.backend.enqueue(scope, id, async move {
            chain.run(command, cancellation, slots, sender).await;
        })?;
        Ok(Reply::waiting(receiver))
    }
}

/// Collects and orders handler links before building a pipeline.
pub struct Builder<C: Command, F: Finalizer<C>> {
    backend: crate::BackendScheduler,
    links: Vec<Link<C>>,
    finalizer: Arc<F>,
}

impl<C: Command, F: Finalizer<C>> Builder<C, F> {
    pub fn handler(mut self, options: CallbackOptions, handler: impl Handler<C>) -> Self {
        self.links.push(Link {
            options,
            handler: Arc::new(handler),
        });
        self
    }

    pub fn build(mut self) -> Pipeline<C, F> {
        self.links
            .sort_by_key(|link| std::cmp::Reverse(link.options.priority));
        Pipeline {
            backend: self.backend,
            links: self.links.into(),
            finalizer: self.finalizer,
        }
    }
}

pub(crate) struct Chain<C: Command, F: Finalizer<C>> {
    links: Arc<[Link<C>]>,
    finalizer: Arc<F>,
}

impl<C, F> Chain<C, F>
where
    C: Command,
    F: Finalizer<C>,
{
    pub(crate) async fn run(
        self: Arc<Self>,
        command: EventEnvelope<C>,
        cancellation: Cancellation,
        slots: Option<F::Slots>,
        reply: futures::channel::oneshot::Sender<Result<C::Output, C::Error>>,
    ) {
        let started = Instant::now();
        let slot = match slots.map_or_else(|| reserve_slot(&*self.finalizer, &command), Ok) {
            Ok(slot) => slot,
            Err(error) => {
                send(reply, Err(error));
                return;
            }
        };
        let outcome = self.execute(&command, cancellation).await;
        let (observation, result) = match outcome {
            Ok((committed, handlers, stopped)) => (
                DispatchObservation {
                    event_id: command.metadata().id,
                    handlers,
                    stopped,
                    elapsed: started.elapsed(),
                },
                Ok(committed),
            ),
            Err(error) => (
                DispatchObservation {
                    event_id: command.metadata().id,
                    handlers: 0,
                    stopped: false,
                    elapsed: started.elapsed(),
                },
                Err(error),
            ),
        };
        let (delivery, result) = publish_once(&*self.finalizer, slot, &command, result);
        if delivery.wait().await.is_err() {
            self.finalizer
                .diverged(command.metadata(), "terminal delivery was interrupted");
        }
        if std::panic::catch_unwind(AssertUnwindSafe(|| self.finalizer.observe(observation)))
            .is_err()
        {
            tracing::error!("scheduler finalizer observation panicked");
        }
        send(reply, result);
    }

    async fn execute(
        &self,
        command: &EventEnvelope<C>,
        cancellation: Cancellation,
    ) -> Result<(F::Committed, usize, bool), C::Error> {
        if cancellation.is_cancelled() {
            return Err(SchedulerError::Cancelled.into());
        }
        let metadata = *command.metadata();
        let finalizer = Arc::clone(&self.finalizer);
        let (progress, mut updates) = tokio::sync::watch::channel(None);
        let context = CommandContext {
            cancellation: cancellation.clone(),
            progress,
        };
        let chain = run_chain(&self.links, command, context.clone());
        tokio::pin!(chain);
        let prepared = loop {
            tokio::select! {
                result = &mut chain => break result,
                Ok(()) = updates.changed() => {
                    report_progress(&*finalizer, &metadata, &mut updates);
                }
            }
        };
        if updates.has_changed().unwrap_or(false) {
            report_progress(&*finalizer, &metadata, &mut updates);
        }
        if !cancellation.begin_finalization() {
            return Err(SchedulerError::Cancelled.into());
        }
        let (prepared, handlers, stopped) = prepared?;
        let committed = commit_once(&*self.finalizer, command, prepared).await?;
        Ok((committed, handlers, stopped))
    }
}

fn report_progress<C: Command, F: Finalizer<C>>(
    finalizer: &F,
    metadata: &EventMetadata,
    updates: &mut tokio::sync::watch::Receiver<Option<C::Progress>>,
) {
    let sample = *updates.borrow_and_update();
    if let Some(sample) = sample
        && std::panic::catch_unwind(AssertUnwindSafe(|| finalizer.progress(metadata, sample)))
            .is_err()
    {
        tracing::error!("scheduler progress callback panicked");
    }
}

fn reserve_slot<C: Command, F: Finalizer<C>>(
    finalizer: &F,
    command: &EventEnvelope<C>,
) -> Result<F::Slots, C::Error> {
    match std::panic::catch_unwind(AssertUnwindSafe(|| finalizer.reserve(command))) {
        Ok(result) => result,
        Err(_) => finalizer.diverged(command.metadata(), "reservation panicked"),
    }
}

async fn commit_once<C, F>(
    finalizer: &F,
    command: &EventEnvelope<C>,
    prepared: C::Prepared,
) -> Result<F::Committed, C::Error>
where
    C: Command,
    F: Finalizer<C>,
{
    match AssertUnwindSafe(async { finalizer.commit(command, prepared).await })
        .catch_unwind()
        .await
    {
        Ok(result) => result,
        Err(_) => finalizer.diverged(command.metadata(), "commit panicked"),
    }
}

fn publish_once<C, F>(
    finalizer: &F,
    slot: F::Slots,
    command: &EventEnvelope<C>,
    result: Result<F::Committed, C::Error>,
) -> (axlauncher_event::Delivery, Result<C::Output, C::Error>)
where
    C: Command,
    F: Finalizer<C>,
{
    match std::panic::catch_unwind(AssertUnwindSafe(|| {
        finalizer.publish(slot, command, result)
    })) {
        Ok(published) => published,
        Err(_) => finalizer.diverged(command.metadata(), "publication panicked"),
    }
}

async fn run_chain<C: Command>(
    links: &[Link<C>],
    command: &EventEnvelope<C>,
    context: CommandContext<C::Progress>,
) -> Result<(C::Prepared, usize, bool), C::Error> {
    let mut prepared = None;
    let mut handlers = 0;
    for link in links {
        let call = async {
            link.handler
                .handle(command, context.clone(), &mut prepared)
                .await
        };
        match contain(link.options.timeout, call).await {
            Ok(Ok(HandlerOutcome::Continue)) => handlers += 1,
            Ok(Ok(HandlerOutcome::StopPropagation)) => {
                handlers += 1;
                return prepared
                    .map(|prepared| (prepared, handlers, true))
                    .ok_or_else(|| SchedulerError::Unhandled.into());
            }
            Ok(Err(error)) => return Err(error),
            Err(Contained::TimedOut) => {
                return Err(SchedulerError::TimedOut(link.options.id).into());
            }
            Err(Contained::Panicked) => {
                return Err(SchedulerError::Panicked(link.options.id).into());
            }
        }
    }
    prepared
        .map(|prepared| (prepared, handlers, false))
        .ok_or_else(|| SchedulerError::Unhandled.into())
}

enum Contained {
    TimedOut,
    Panicked,
}

async fn contain<T>(timeout: Duration, future: impl Future<Output = T>) -> Result<T, Contained> {
    let result = AssertUnwindSafe(async { tokio::time::timeout(timeout, future).await })
        .catch_unwind()
        .await;
    match result {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(_)) => Err(Contained::TimedOut),
        Err(_) => Err(Contained::Panicked),
    }
}

fn send<T>(sender: futures::channel::oneshot::Sender<T>, value: T) {
    if sender.send(value).is_err() {
        tracing::debug!("scheduler reply receiver was dropped");
    }
}

#[cfg(test)]
#[path = "../../../tests/shared/scheduler-backend/src/pipeline.rs"]
mod tests;
