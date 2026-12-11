// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{HashMap, VecDeque};
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex, MutexGuard};

use axlauncher_scheduler::{
    CallbackOptions, EventEnvelope, EventId, EventMetadata, EventPayload, EventScope, Reply,
    SchedulerError,
};
use futures::FutureExt;
use futures::future::BoxFuture;
use tokio::sync::Notify;

use crate::lane::IdWindow;
use crate::limits::Limits;

/// The backend role instance. Core owns it; the frontend package cannot name it.
#[derive(Clone)]
pub struct BackendScheduler {
    shared: Arc<Shared>,
}

struct Shared {
    runtime: tokio::runtime::Handle,
    limits: Limits,
    state: Mutex<State>,
    drained: Notify,
}

struct State {
    closed: bool,
    lanes: HashMap<EventScope, Lane>,
    ids: IdWindow,
    queue_limit: usize,
    active_limit: usize,
}

struct Lane {
    waiting: VecDeque<Job>,
    running: bool,
}

struct Job {
    id: EventId,
    work: BoxFuture<'static, ()>,
}

impl BackendScheduler {
    pub fn new(runtime: tokio::runtime::Handle, limits: Limits) -> Self {
        Self {
            shared: Arc::new(Shared {
                runtime,
                limits,
                state: Mutex::new(State {
                    closed: false,
                    lanes: HashMap::new(),
                    ids: IdWindow::new(limits.deduplication_window()),
                    queue_limit: limits.queued_per_scope(),
                    active_limit: limits.active_scopes(),
                }),
                drained: Notify::new(),
            }),
        }
    }

    /// Runs a read-only query through the same admission and drain as commands.
    pub fn query<Q, T, E, F>(
        &self,
        query: EventEnvelope<Q>,
        options: CallbackOptions,
        read: impl FnOnce(Q) -> F + Send + 'static,
    ) -> Reply<T, E>
    where
        Q: EventPayload + Clone,
        T: Send + 'static,
        E: From<SchedulerError> + Send + 'static,
        F: std::future::Future<Output = Result<T, E>> + Send,
    {
        let (sender, receiver) = futures::channel::oneshot::channel();
        let metadata = *query.metadata();
        let payload = query.payload().clone();
        let read = async move { read(payload).await };
        let result = self.enqueue(
            metadata.scope,
            metadata.id,
            run_query(options, read, sender),
        );
        match result {
            Ok(()) => Reply::waiting(receiver),
            Err(error) => Reply::ready(Err(error.into())),
        }
    }

    /// Admits a commit and keeps its lane until the write and publication finish.
    ///
    /// An admitted commit drains even if the caller drops its reply.
    pub fn commit<T, E>(
        &self,
        cause: &EventMetadata,
        work: impl Future<Output = Result<T, E>> + Send + 'static,
    ) -> Reply<T, E>
    where
        T: Send + 'static,
        E: From<SchedulerError> + Send + 'static,
    {
        let (sender, receiver) = futures::channel::oneshot::channel();
        let work = async move { send_reply(sender, work.await) };
        match self.enqueue(cause.scope, cause.id, work) {
            Ok(()) => Reply::waiting(receiver),
            Err(error) => Reply::ready(Err(error.into())),
        }
    }

    /// Admits prepared work into the lane for `scope` and returns admission.
    pub(crate) fn enqueue(
        &self,
        scope: EventScope,
        id: EventId,
        work: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> Result<(), SchedulerError> {
        let mut state = self.shared.state();
        if state.closed {
            return Err(SchedulerError::Closed);
        }
        state.ids.begin(id)?;
        let start = push(&mut state, scope, id, work.boxed())?;
        drop(state);
        if start {
            let runner = Runner {
                shared: Arc::clone(&self.shared),
                scope,
            };
            drop(self.shared.runtime.spawn(runner.run()));
        }
        Ok(())
    }

    /// Stops admission. Admitted commands continue to drain.
    pub fn close(&self) {
        self.shared.state().closed = true;
        self.shared.drained.notify_waiters();
    }

    /// Resolves once closed and every admitted command has replied.
    pub async fn drained(&self) {
        let shared = Arc::clone(&self.shared);
        shared.drained().await;
    }
    pub fn limits(&self) -> Limits {
        self.shared.limits
    }
}

/// Runs one read until it finishes or its caller drops the reply.
async fn run_query<T, E: From<SchedulerError>>(
    options: CallbackOptions,
    read: impl Future<Output = Result<T, E>>,
    mut sender: futures::channel::oneshot::Sender<Result<T, E>>,
) {
    let read = AssertUnwindSafe(tokio::time::timeout(options.timeout, read)).catch_unwind();
    let result = tokio::select! {
        biased;
        () = sender.cancellation() => {
            tracing::debug!("scheduler query stopped after its receiver was dropped");
            return;
        }
        result = read => result,
    };
    let result = match result {
        Ok(Ok(reply)) => reply,
        Ok(Err(_elapsed)) => Err(SchedulerError::TimedOut(options.id).into()),
        Err(_) => Err(SchedulerError::Panicked(options.id).into()),
    };
    send_reply(sender, result);
}

fn send_reply<T>(sender: futures::channel::oneshot::Sender<T>, result: T) {
    if sender.send(result).is_err() {
        tracing::debug!("scheduler reply receiver was dropped");
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn drained_now(&self) -> bool {
        let state = self.state();
        state.closed && state.lanes.is_empty()
    }

    async fn drained(&self) {
        let mut notified = self.drained.notified();
        while !self.drained_now() {
            notified.await;
            notified = self.drained.notified();
        }
    }
}

fn push(
    state: &mut State,
    scope: EventScope,
    id: EventId,
    work: BoxFuture<'static, ()>,
) -> Result<bool, SchedulerError> {
    if let Some(lane) = state.lanes.get_mut(&scope) {
        if lane.waiting.len() >= state.queue_limit {
            return Err(busy(state, id));
        }
        lane.waiting.push_back(Job { id, work });
        let start = !lane.running;
        lane.running = true;
        return Ok(start);
    }
    if state.lanes.len() >= state.active_limit {
        return Err(busy(state, id));
    }
    state.lanes.insert(
        scope,
        Lane {
            waiting: VecDeque::from([Job { id, work }]),
            running: true,
        },
    );
    Ok(true)
}

fn busy(state: &mut State, id: EventId) -> SchedulerError {
    state.ids.abandoned(id);
    SchedulerError::Busy
}

struct Runner {
    shared: Arc<Shared>,
    scope: EventScope,
}

impl Runner {
    async fn run(self) {
        while let Some(job) = self.next() {
            run_job(&self.shared, job).await;
        }
    }

    fn next(&self) -> Option<Job> {
        let mut state = self.shared.state();
        let lane = state.lanes.get_mut(&self.scope)?;
        let job = lane.waiting.pop_front();
        if job.is_none() {
            state.lanes.remove(&self.scope);
            self.shared.drained.notify_waiters();
        }
        job
    }
}

async fn run_job(shared: &Arc<Shared>, job: Job) {
    let Job { id, work } = job;
    if AssertUnwindSafe(work).catch_unwind().await.is_err() {
        tracing::error!(event_id = %id.as_uuid(), "scheduler lane job panicked");
    }
    let mut state = shared.state();
    state.ids.finish(id);
    drop(state);
    shared.drained.notify_waiters();
}

#[cfg(test)]
#[path = "../../../tests/shared/scheduler-backend/src/scheduler.rs"]
mod tests;
