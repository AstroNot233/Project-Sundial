// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use axlauncher_event::{EventBus, EventScope, ReserveError};
use axlauncher_storage::DataDir;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{
    ContentError, ContentInstance, ContentList, ProjectRef, RefreshError, RefreshMode,
    RefreshOutcome, RefreshTicket, listing::cached_entries, observe::ContentObservation, round,
    runtime, timing,
};

mod list_reads;
mod operations;
mod project_refresh;

pub(super) use operations::OperationHold;

const MAX_ACTIVE_REFRESHES: usize = 2;
const MAX_ADMITTED_REFRESHES: usize = 8;

pub(in crate::desktop) struct ContentTasks {
    state: Arc<Mutex<State>>,
    idle: Condvar,
    active: Semaphore,
    shutdown: CancellationToken,
    revision: AtomicU64,
    reads: list_reads::ListReads,
}

#[derive(Default)]
struct State {
    closed: bool,
    scopes: HashMap<PathBuf, Uuid>,
    refreshes: HashMap<PathBuf, Active>,
    projects: HashMap<ProjectRef, RefreshTicket>,
    moving: HashMap<PathBuf, usize>,
    running: HashMap<PathBuf, usize>,
    operations: HashSet<PathBuf>,
    mutating: HashSet<PathBuf>,
}

struct Active {
    instance: ContentInstance,
    slot: Arc<Slot>,
    pending: Option<RefreshMode>,
}

pub(super) struct Slot {
    ticket: RefreshTicket,
    stop: CancellationToken,
    snapshot: Mutex<Option<Arc<ContentList>>>,
}

impl Slot {
    fn apply_sample(
        &self,
        update: Option<(Vec<super::ContentEntry>, usize, usize)>,
        revision: u64,
    ) -> (usize, usize, usize) {
        let Some((entries, hashed, resolved)) = update else {
            return (0, 0, 0);
        };
        let files = entries.len();
        self.publish(ContentList {
            entries,
            refresh: Some(self.ticket()),
            revision,
        });
        (files, hashed, resolved)
    }

    pub(super) fn ticket(&self) -> RefreshTicket {
        self.ticket
    }

    pub(super) fn stop(&self) -> &CancellationToken {
        &self.stop
    }

    pub(super) fn publish(&self, list: ContentList) {
        *self.snapshot.lock().expect("instance content snapshot") = Some(Arc::new(list));
    }
}

impl ContentTasks {
    pub(in crate::desktop) fn new() -> Self {
        Self {
            state: Arc::default(),
            idle: Condvar::new(),
            active: Semaphore::new(MAX_ACTIVE_REFRESHES),
            shutdown: CancellationToken::new(),
            revision: AtomicU64::new(0),
            reads: list_reads::ListReads::default(),
        }
    }

    pub(in crate::desktop) fn scope(&self, path: &Path) -> EventScope {
        let mut state = self.state.lock().expect("content tasks");
        EventScope::Instance(
            *state
                .scopes
                .entry(path.to_owned())
                .or_insert_with(Uuid::new_v4),
        )
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub(super) fn next_revision(&self) -> u64 {
        self.revision.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub(super) fn running(&self, instance: &ContentInstance) -> Option<RefreshTicket> {
        self.slot(instance).map(|slot| slot.ticket())
    }

    pub(super) fn snapshot(&self, instance: &ContentInstance) -> Option<Arc<ContentList>> {
        self.slot(instance)?
            .snapshot
            .lock()
            .expect("instance content snapshot")
            .clone()
    }

    pub(super) fn list(&self, instance: &ContentInstance) -> Result<ContentList, ContentError> {
        if let Some(snapshot) = self.snapshot(instance) {
            return Ok(snapshot.as_ref().clone());
        }
        let revision = self.revision();
        let entries = cached_entries(instance)?;
        if let Some(snapshot) = self.snapshot(instance) {
            return Ok(snapshot.as_ref().clone());
        }
        Ok(ContentList {
            entries,
            refresh: self.running(instance),
            revision,
        })
    }

    fn slot(&self, instance: &ContentInstance) -> Option<Arc<Slot>> {
        let state = self.state.lock().expect("content tasks");
        state
            .refreshes
            .get(instance.directory())
            .filter(|active| active.instance == *instance)
            .map(|active| Arc::clone(&active.slot))
    }

    #[cfg(test)]
    pub(super) fn refresh_stop_for_test(&self, instance: &ContentInstance) -> CancellationToken {
        self.slot(instance)
            .expect("active test refresh")
            .stop()
            .clone()
    }

    pub(super) fn refresh(
        self: &Arc<Self>,
        bus: &EventBus,
        data: &DataDir,
        instance: &ContentInstance,
        mode: RefreshMode,
    ) -> Result<RefreshTicket, RefreshError> {
        let runtime = runtime().ok_or(RefreshError::Runtime)?;
        let scope = self.scope(instance.directory());
        let mut state = self.state.lock().expect("content tasks");
        if state.closed {
            return Err(RefreshError::Closed);
        }
        if state.moving.contains_key(instance.directory())
            || state.operations.contains(instance.directory())
        {
            return Err(RefreshError::Busy);
        }
        if let Some(active) = state.refreshes.get_mut(instance.directory()) {
            return active.coalesce(instance, mode);
        }
        if state.full() {
            return Err(RefreshError::Busy);
        }
        let terminal = bus
            .reserve(EventScope::System, Duration::ZERO)
            .map_err(admission_error)?;
        let ticket = RefreshTicket {
            terminal: terminal.id(),
        };
        let slot = Arc::new(Slot {
            ticket,
            stop: self.shutdown.child_token(),
            snapshot: Mutex::default(),
        });
        state.refreshes.insert(
            instance.directory().to_owned(),
            Active {
                instance: instance.clone(),
                slot: Arc::clone(&slot),
                pending: None,
            },
        );
        let job = Job {
            tasks: Arc::clone(self),
            data: data.clone(),
            instance: instance.clone(),
            slot,
            observe: ContentObservation::new(bus.clone(), scope, terminal),
        };
        runtime.spawn(job.run(mode, Instant::now()));
        Ok(ticket)
    }

    pub(in crate::desktop) fn close(&self) {
        self.state.lock().expect("content tasks").closed = true;
        self.shutdown.cancel();
    }

    pub(in crate::desktop) fn hold_running(
        self: &Arc<Self>,
        directory: &Path,
    ) -> Result<RunningHold, ReserveError> {
        let mut state = self.state.lock().expect("content tasks");
        if state.mutating.contains(directory) {
            return Err(ReserveError::TimedOut);
        }
        *state.running.entry(directory.to_owned()).or_default() += 1;
        Ok(RunningHold {
            state: Arc::clone(&self.state),
            path: directory.to_owned(),
        })
    }

    #[cfg(test)]
    pub(in crate::desktop) fn is_running(&self, directory: &Path) -> bool {
        self.state
            .lock()
            .expect("content tasks")
            .running
            .contains_key(directory)
    }

    pub(in crate::desktop) fn release(
        self: &Arc<Self>,
        path: &Path,
        timeout: Duration,
    ) -> io::Result<FolderRelease> {
        self.release_folder(path, timeout, false)
    }

    fn release_folder(
        self: &Arc<Self>,
        path: &Path,
        timeout: Duration,
        operation: bool,
    ) -> io::Result<FolderRelease> {
        let mut state = self.state.lock().expect("content tasks");
        if !operation && state.operations.contains(path) {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        *state.moving.entry(path.to_owned()).or_default() += 1;
        if let Some(active) = state.refreshes.get(path) {
            active.slot.stop().cancel();
        }
        let release = FolderRelease {
            state: Arc::clone(&self.state),
            path: path.to_owned(),
        };
        let (state, _) = self
            .idle
            .wait_timeout_while(state, timeout, |state| state.refreshes.contains_key(path))
            .expect("wait for content tasks");
        let busy = state.refreshes.contains_key(path);
        drop(state);
        if busy {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "instance content refresh is still active",
            ));
        }
        Ok(release)
    }
}

pub(in crate::desktop) struct RunningHold {
    state: Arc<Mutex<State>>,
    path: PathBuf,
}

impl Drop for RunningHold {
    fn drop(&mut self) {
        let mut state = self.state.lock().expect("content tasks");
        let count = state
            .running
            .get_mut(&self.path)
            .expect("running instance hold");
        *count -= 1;
        if *count == 0 {
            state.running.remove(&self.path);
        }
    }
}

impl State {
    fn full(&self) -> bool {
        self.refreshes.len() + self.projects.len() + self.operations.len() >= MAX_ADMITTED_REFRESHES
    }
}

impl Active {
    fn coalesce(
        &mut self,
        instance: &ContentInstance,
        mode: RefreshMode,
    ) -> Result<RefreshTicket, RefreshError> {
        if self.instance != *instance || self.slot.stop().is_cancelled() {
            return Err(RefreshError::Busy);
        }
        self.pending = self.pending.max(Some(mode));
        Ok(self.slot.ticket())
    }
}

fn admission_error(error: ReserveError) -> RefreshError {
    match error {
        ReserveError::Closed => RefreshError::Closed,
        ReserveError::TimedOut => RefreshError::Busy,
    }
}

pub(in crate::desktop) struct FolderRelease {
    state: Arc<Mutex<State>>,
    path: PathBuf,
}

impl Drop for FolderRelease {
    fn drop(&mut self) {
        let mut state = self.state.lock().expect("content tasks");
        let count = state
            .moving
            .get_mut(&self.path)
            .expect("active folder release");
        *count -= 1;
        if *count == 0 {
            state.moving.remove(&self.path);
        }
    }
}

struct Job {
    tasks: Arc<ContentTasks>,
    data: DataDir,
    instance: ContentInstance,
    slot: Arc<Slot>,
    observe: ContentObservation,
}

impl Job {
    async fn run(mut self, mode: RefreshMode, queued: Instant) {
        self.observe.progress(
            super::ContentStage::Queued,
            self.tasks.next_revision(),
            0,
            0,
            0,
        );
        let tasks = Arc::clone(&self.tasks);
        let permit = tokio::select! {
            biased;
            () = self.slot.stop().cancelled() => None,
            permit = tasks.active.acquire() => permit.ok(),
        };
        timing::record(
            self.slot.ticket().terminal,
            "refresh.queue",
            queued,
            format_args!("acquired={}", permit.is_some()),
        );
        let Some(_permit) = permit else {
            self.observe.finish(RefreshOutcome::Canceled);
            return;
        };
        let mut next = Some(mode);
        while let Some(mode) = next {
            let outcome = self.round(mode).await;
            next = self.finish_or_repeat(outcome);
        }
    }

    async fn round(&mut self, mode: RefreshMode) -> RefreshOutcome {
        let tasks = &self.tasks;
        let slot = &self.slot;
        let observe = &mut self.observe;
        let started = Instant::now();
        let outcome = round::run(
            &self.data,
            &self.instance,
            slot.stop(),
            mode,
            slot.ticket().terminal,
            |stage, update| {
                let revision = tasks.next_revision();
                let (files, hashed, resolved) = slot.apply_sample(update, revision);
                timing::record(slot.ticket().terminal, "refresh.sample", started, format_args!("stage={stage:?} revision={revision} files={files} hashed={hashed} resolved={resolved}"));
                observe.progress(stage, revision, files, hashed, resolved);
            },
        )
        .await;
        let dispatch_started = Instant::now();
        observe.settle_progress().await;
        timing::record(
            slot.ticket().terminal,
            "refresh.progress_dispatch",
            dispatch_started,
            format_args!(""),
        );
        timing::record(
            slot.ticket().terminal,
            "refresh.round",
            started,
            format_args!("mode={mode:?} outcome={outcome:?}"),
        );
        outcome
    }

    fn finish_or_repeat(&mut self, outcome: RefreshOutcome) -> Option<RefreshMode> {
        let mut state = self.tasks.state.lock().expect("content tasks");
        let active = state
            .refreshes
            .get_mut(self.instance.directory())
            .expect("active content task");
        let canceled = self.slot.stop().is_cancelled();
        if !canceled && let Some(pending) = active.pending.take() {
            return Some(pending);
        }
        self.observe.finish(if canceled {
            RefreshOutcome::Canceled
        } else {
            outcome
        });
        state.refreshes.remove(self.instance.directory());
        self.tasks.idle.notify_all();
        None
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut state = self.tasks.state.lock().expect("content tasks");
        let path = self.instance.directory();
        if state
            .refreshes
            .get(path)
            .is_some_and(|active| active.slot.ticket() == self.slot.ticket())
        {
            state.refreshes.remove(path);
            self.tasks.idle.notify_all();
        }
    }
}
