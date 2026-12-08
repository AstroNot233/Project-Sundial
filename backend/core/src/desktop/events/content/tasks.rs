// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;

use axlauncher_event::{EventBus, EventScope, ReserveError};
use axlauncher_storage::DataDir;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{
    ContentError, ContentInstance, ContentList, ProjectRef, RefreshError, RefreshMode,
    RefreshOutcome, RefreshTicket, listing::cached_entries, observe::ContentObservation, round,
    runtime,
};

mod access;
mod list_reads;
mod maintenance;
mod project_refresh;

pub(in crate::desktop) use access::DirectoryHold;
use access::{DirectoryAccess, RefreshSettlement};

const MAX_ACTIVE_REFRESHES: usize = 2;
const MAX_ADMITTED_REFRESHES: usize = 8;

pub(in crate::desktop) struct ContentTasks {
    state: Arc<Mutex<State>>,
    settled: Arc<RefreshSettlement>,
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
    projects: HashMap<PathBuf, HashMap<ProjectRef, ActiveProject>>,
    directories: HashMap<PathBuf, DirectoryAccess>,
    maintenance: Option<CancellationToken>,
}

struct ActiveProject {
    scope: EventScope,
    ticket: RefreshTicket,
    stop: CancellationToken,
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
            settled: Arc::default(),
            active: Semaphore::new(MAX_ACTIVE_REFRESHES),
            shutdown: CancellationToken::new(),
            revision: AtomicU64::new(0),
            reads: list_reads::ListReads::default(),
        }
    }

    pub(in crate::desktop) fn scope(&self, path: &Path) -> EventScope {
        let mut state = lock_state(&self.state);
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
        let state = lock_state(&self.state);
        state
            .refreshes
            .get(instance.game_directory())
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
        let mut state = lock_state(&self.state);
        if state.closed {
            return Err(RefreshError::Closed);
        }
        if !state.allows_refresh(instance.game_directory()) {
            return Err(RefreshError::Busy);
        }
        if let Some(active) = state.refreshes.get_mut(instance.game_directory()) {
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
        state.interrupt_maintenance();
        let slot = Arc::new(Slot {
            ticket,
            stop: self.shutdown.child_token(),
            snapshot: Mutex::default(),
        });
        state.refreshes.insert(
            instance.game_directory().to_owned(),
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
        runtime.spawn(job.run(mode));
        Ok(ticket)
    }

    pub(in crate::desktop) fn close(&self) {
        lock_state(&self.state).closed = true;
        self.shutdown.cancel();
    }

    pub(super) fn shutdown(&self) -> CancellationToken {
        self.shutdown.clone()
    }

    pub(super) fn is_shutting_down(&self) -> bool {
        self.shutdown.is_cancelled()
    }
}

fn lock_state(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl State {
    fn full(&self) -> bool {
        let projects = self.projects.values().map(HashMap::len).sum::<usize>();
        let operations = self
            .directories
            .values()
            .filter(|access| access.has_operation())
            .count();
        self.refreshes.len() + projects + operations >= MAX_ADMITTED_REFRESHES
    }

    fn allows_refresh(&self, path: &Path) -> bool {
        self.directories
            .get(path)
            .is_none_or(DirectoryAccess::allows_refresh)
    }

    fn cancel_refreshes(&self, path: &Path) {
        if let Some(active) = self.refreshes.get(path) {
            active.slot.stop().cancel();
        }
        self.projects
            .get(path)
            .into_iter()
            .flat_map(HashMap::values)
            .for_each(|active| active.stop.cancel());
    }

    fn refreshing(&self, path: &Path) -> bool {
        self.refreshes.contains_key(path) || self.projects.contains_key(path)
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

struct Job {
    tasks: Arc<ContentTasks>,
    data: DataDir,
    instance: ContentInstance,
    slot: Arc<Slot>,
    observe: ContentObservation,
}

impl Job {
    async fn run(mut self, mode: RefreshMode) {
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
        let outcome = round::run(
            &self.data,
            &self.instance,
            slot.stop(),
            mode,
            |stage, update| {
                let revision = tasks.next_revision();
                let (files, hashed, resolved) = slot.apply_sample(update, revision);
                observe.progress(stage, revision, files, hashed, resolved);
            },
        )
        .await;
        observe.settle_progress().await;
        outcome
    }

    fn finish_or_repeat(&mut self, outcome: RefreshOutcome) -> Option<RefreshMode> {
        let mut state = lock_state(&self.tasks.state);
        let active = state
            .refreshes
            .get_mut(self.instance.game_directory())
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
        state.refreshes.remove(self.instance.game_directory());
        self.tasks.settled.notify();
        None
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut state = lock_state(&self.tasks.state);
        let path = self.instance.game_directory();
        if state
            .refreshes
            .get(path)
            .is_some_and(|active| active.slot.ticket() == self.slot.ticket())
        {
            state.refreshes.remove(path);
            self.tasks.settled.notify();
        }
    }
}
