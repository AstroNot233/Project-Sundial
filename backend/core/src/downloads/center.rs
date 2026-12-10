// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Session-scoped task storage and coalesced structural notifications.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axlauncher_event::{EventBus, EventEnvelope, EventOrigin, EventScope, PublishRejection};
use axlauncher_observability::Metrics;
use axlauncher_worker::Cancellation;

use super::download_progress::TransferProgress;
use tokio::{runtime::Handle, sync::watch};
use uuid::Uuid;

use super::downloads::{
    DownloadTaskKind, DownloadTasksChanged, DownloadsClosed, NeedsAction, StageKind, StageSnapshot,
    StageState, TaskId, TaskOutcome, TaskSnapshot, TaskState,
};

const FINISHED_LIMIT: usize = 100;
const LABEL_LIMIT: usize = 160;
const PUBLISH_RETRY: Duration = Duration::from_millis(20);

#[derive(Clone)]
pub struct DownloadCenter(pub(super) Arc<Inner>);

pub(super) struct Inner {
    state: Mutex<State>,
    revisions: watch::Sender<u64>,
    runtime: Handle,
}

#[derive(Default)]
struct State {
    tasks: HashMap<TaskId, Entry>,
    finished: VecDeque<TaskId>,
    revision: u64,
    closed: bool,
}

pub(super) struct Entry {
    pub(super) state: TaskState,
    pub(super) stages: Vec<Stage>,
    cancellation: Cancellation,
    kind: DownloadTaskKind,
    label: String,
    started: Instant,
    finished: Option<Instant>,
}

pub(super) struct Stage {
    pub(super) kind: StageKind,
    pub(super) state: StageState,
    pub(super) progress: Arc<TransferProgress>,
}

impl DownloadCenter {
    pub(in crate::desktop) fn new(bus: EventBus, runtime: &Handle) -> Self {
        let (revisions, changed) = watch::channel(0);
        drop(runtime.spawn(publish_revisions(bus, changed)));
        Self(Arc::new(Inner {
            state: Mutex::default(),
            revisions,
            runtime: runtime.clone(),
        }))
    }

    /// The shared runtime that drives this center's transfers.
    pub(in crate::desktop) fn runtime(&self) -> crate::desktop::DesktopRuntime {
        crate::desktop::DesktopRuntime(self.0.runtime.clone())
    }

    pub fn snapshot(&self) -> (u64, Vec<TaskSnapshot>) {
        let state = self.0.lock();
        let mut tasks: Vec<_> = state
            .tasks
            .iter()
            .map(|(&id, entry)| entry.snapshot(id))
            .collect();
        tasks.sort_unstable_by_key(|task| {
            (task.finished().is_some(), std::cmp::Reverse(task.started()))
        });
        (state.revision, tasks)
    }

    pub fn cancel(&self, id: TaskId) -> bool {
        let mut state = self.0.lock();
        let Some(task) = state.tasks.get(&id) else {
            return false;
        };
        if !matches!(
            task.state,
            TaskState::Running
                | TaskState::NeedsAction(NeedsAction::ChooseOptions { .. } | NeedsAction::Review)
        ) || !task.cancellation.try_cancel()
        {
            return false;
        }
        self.0.changed(&mut state);
        true
    }

    pub fn clear_finished(&self) {
        let mut state = self.0.lock();
        if !state.finished.is_empty() {
            state.tasks.retain(|_, task| task.finished.is_none());
            state.finished.clear();
            self.0.changed(&mut state);
        }
    }

    pub(in crate::desktop) fn close(&self) {
        let mut state = self.0.lock();
        if state.closed {
            return;
        }
        state.closed = true;
        let had_running = state.tasks.values().any(|task| task.finished.is_none());
        for task in state.tasks.values().filter(|task| task.finished.is_none()) {
            task.cancellation.cancel();
        }
        if had_running {
            self.0.changed(&mut state);
        }
    }
}

impl Inner {
    pub(super) fn insert(
        &self,
        kind: DownloadTaskKind,
        label: &str,
        planned: &[StageKind],
        cancellation: Cancellation,
    ) -> Result<TaskId, DownloadsClosed> {
        let mut state = self.lock();
        if state.closed {
            return Err(DownloadsClosed);
        }
        let id = TaskId(Uuid::new_v4());
        state.tasks.insert(
            id,
            Entry {
                state: TaskState::Running,
                stages: planned.iter().copied().map(Stage::new).collect(),
                cancellation,
                kind,
                label: label
                    .chars()
                    .filter(|character| !character.is_control())
                    .take(LABEL_LIMIT)
                    .collect(),
                started: Instant::now(),
                finished: None,
            },
        );
        Metrics::global().counter("download.tasks.started").inc();
        self.changed(&mut state);
        Ok(id)
    }

    pub(super) fn update(&self, id: TaskId, update: impl FnOnce(&mut Entry) -> bool) {
        let mut state = self.lock();
        if let Some(entry) = state.tasks.get_mut(&id)
            && entry.finished.is_none()
            && update(entry)
        {
            self.changed(&mut state);
        }
    }

    pub(super) fn abort_commit(&self, id: TaskId) {
        let mut state = self.lock();
        let closed = state.closed;
        let Some(entry) = state.tasks.get_mut(&id) else {
            return;
        };
        if !entry.cancellation.abort_commit() {
            return;
        }
        if closed {
            entry.cancellation.cancel();
        }
        self.changed(&mut state);
    }

    pub(super) fn finish(&self, id: TaskId, outcome: Option<TaskOutcome>) {
        let mut state = self.lock();
        let Some(entry) = state.tasks.get_mut(&id) else {
            return;
        };
        let outcome = outcome.unwrap_or_else(|| entry.dropped_outcome());
        entry.finish(outcome);
        state.finished.push_back(id);
        if state.finished.len() > FINISHED_LIMIT
            && let Some(oldest) = state.finished.pop_front()
        {
            state.tasks.remove(&oldest);
        }
        self.changed(&mut state);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn changed(&self, state: &mut State) {
        state.revision = state.revision.saturating_add(1);
        self.revisions.send_replace(state.revision);
    }
}

impl Entry {
    fn dropped_outcome(&self) -> TaskOutcome {
        if matches!(self.state, TaskState::NeedsAction(_)) || self.cancellation.is_cancelled() {
            TaskOutcome::Cancelled
        } else {
            TaskOutcome::Failed
        }
    }

    fn snapshot(&self, id: TaskId) -> TaskSnapshot {
        let stages = self
            .stages
            .iter()
            .map(|stage| StageSnapshot::new(stage.kind, stage.state, stage.progress.snapshot()))
            .collect();
        TaskSnapshot::new(
            id,
            self.kind,
            self.label.clone(),
            self.state,
            stages,
            (self.started, self.finished),
            &self.cancellation,
        )
    }

    fn finish(&mut self, outcome: TaskOutcome) {
        self.state = outcome.into();
        self.finished = Some(Instant::now());
        for stage in &mut self.stages {
            stage.settle(outcome);
        }
        Metrics::global()
            .counter(match outcome {
                TaskOutcome::Completed => "download.tasks.completed",
                TaskOutcome::Failed => "download.tasks.failed",
                TaskOutcome::Cancelled => "download.tasks.cancelled",
            })
            .inc();
        let span = tracing::info_span!("download.task", kind = ?self.kind, ?outcome);
        span.in_scope(|| {
            tracing::info!(
                duration_ms = self.started.elapsed().as_millis(),
                "Download task finished"
            )
        });
    }
}

async fn publish_revisions(bus: EventBus, mut revisions: watch::Receiver<u64>) {
    while revisions.changed().await.is_ok() {
        if !publish_latest(&bus, &mut revisions).await {
            return;
        }
    }
}

async fn publish_latest(bus: &EventBus, revisions: &mut watch::Receiver<u64>) -> bool {
    loop {
        let revision = *revisions.borrow_and_update();
        let notice = EventEnvelope::new(
            EventScope::Downloads,
            EventOrigin::System,
            DownloadTasksChanged::new(revision),
        );
        match bus.try_publish(notice).map_err(|error| error.reason()) {
            Ok(_) => return true,
            Err(PublishRejection::ScopeFull | PublishRejection::ActiveScopesFull) => (),
            Err(error) => {
                tracing::debug!(%error, "Stopped download task notifications");
                return false;
            }
        }
        tokio::time::sleep(PUBLISH_RETRY).await;
    }
}

impl Stage {
    fn settle(&mut self, outcome: TaskOutcome) {
        self.state = match (self.state, outcome) {
            (StageState::Pending, _) | (StageState::Running, TaskOutcome::Cancelled) => {
                StageState::Skipped
            }
            (StageState::Running, TaskOutcome::Failed) => StageState::Failed,
            (StageState::Running, TaskOutcome::Completed) => StageState::Done,
            (state, _) => state,
        };
    }

    pub(super) fn new(kind: StageKind) -> Self {
        Self {
            kind,
            state: StageState::Pending,
            progress: Arc::default(),
        }
    }
}
