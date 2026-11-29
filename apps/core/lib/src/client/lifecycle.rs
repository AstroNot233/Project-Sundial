use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

/// The embedded service an observation belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkerKind {
    Downloads,
    Accounts,
    JavaDiscovery,
    InstanceSettings,
    Install,
    Modrinth,
}

impl WorkerKind {
    pub const ALL: [Self; 6] = [
        Self::Downloads,
        Self::Accounts,
        Self::JavaDiscovery,
        Self::InstanceSettings,
        Self::Install,
        Self::Modrinth,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Downloads => "downloads",
            Self::Accounts => "accounts",
            Self::JavaDiscovery => "java-discovery",
            Self::InstanceSettings => "instance-settings",
            Self::Install => "install",
            Self::Modrinth => "modrinth",
        }
    }

    pub const fn code(self) -> u64 {
        match self {
            Self::Downloads => 1,
            Self::Accounts => 2,
            Self::JavaDiscovery => 3,
            Self::InstanceSettings => 4,
            Self::Install => 5,
            Self::Modrinth => 6,
        }
    }
}

/// One host-observed transition in a worker process slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerState {
    Spawn { pid: u32 },
    Ready,
    Busy,
    Idle,
    Drain,
    Reap { clean: bool },
    Crash,
}

/// A credential-free lifecycle record emitted by the host for one worker slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerLifecycle {
    pub kind: WorkerKind,
    pub worker: u64,
    pub state: WorkerState,
}

/// Receives host lifecycle observations. Workers never publish into desktop events.
pub trait LifecycleObserver: Send + Sync {
    fn observe(&self, lifecycle: WorkerLifecycle);
}

static OBSERVERS: Mutex<Vec<(u64, Weak<dyn LifecycleObserver>)>> = Mutex::new(Vec::new());
static NEXT_OBSERVER: AtomicU64 = AtomicU64::new(1);
static NEXT_WORKER: AtomicU64 = AtomicU64::new(1);

/// Removes one host observer when closed or dropped.
#[must_use = "keep the subscription alive while lifecycle observations are wanted"]
pub struct LifecycleSubscription {
    id: Option<u64>,
}

impl LifecycleSubscription {
    pub fn close(&mut self) {
        let Some(id) = self.id.take() else {
            return;
        };
        OBSERVERS
            .lock()
            .expect("worker lifecycle observers")
            .retain(|(candidate, _)| *candidate != id);
    }
}

impl Drop for LifecycleSubscription {
    fn drop(&mut self) {
        self.close();
    }
}

pub fn subscribe_lifecycle(observer: Arc<dyn LifecycleObserver>) -> LifecycleSubscription {
    let id = NEXT_OBSERVER.fetch_add(1, Ordering::Relaxed);
    OBSERVERS
        .lock()
        .expect("worker lifecycle observers")
        .push((id, Arc::downgrade(&observer)));
    LifecycleSubscription { id: Some(id) }
}

pub(crate) fn next_worker_id() -> u64 {
    NEXT_WORKER.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct WorkerSlot {
    pub(crate) kind: WorkerKind,
    pub(crate) worker: u64,
}

pub(crate) fn publish_lifecycle(kind: WorkerKind, worker: u64, state: WorkerState) {
    let observers: Vec<_> = {
        let mut observers = OBSERVERS.lock().expect("worker lifecycle observers");
        observers.retain(|(_, observer)| observer.strong_count() != 0);
        observers
            .iter()
            .filter_map(|(_, observer)| observer.upgrade())
            .collect()
    };
    let lifecycle = WorkerLifecycle {
        kind,
        worker,
        state,
    };
    for observer in observers {
        let _ = catch_unwind(AssertUnwindSafe(|| observer.observe(lifecycle)));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    New,
    Starting,
    Ready,
    Busy,
    Idle,
    Draining,
    Crashed,
    Done,
}

/// The deterministic worker lifecycle order shared by every service slot.
#[derive(Debug)]
pub(crate) struct LifecycleMachine {
    kind: WorkerKind,
    worker: u64,
    phase: Phase,
}

impl LifecycleMachine {
    pub(crate) const fn new(kind: WorkerKind, worker: u64) -> Self {
        Self {
            kind,
            worker,
            phase: Phase::New,
        }
    }

    pub(crate) fn spawned(&mut self, pid: u32) -> Option<WorkerState> {
        if self.phase != Phase::New {
            return None;
        }
        self.phase = Phase::Starting;
        Some(WorkerState::Spawn { pid })
    }

    pub(crate) fn ready(&mut self) -> Option<WorkerState> {
        if self.phase != Phase::Starting {
            return None;
        }
        self.phase = Phase::Ready;
        Some(WorkerState::Ready)
    }

    pub(crate) fn busy(&mut self) -> Option<WorkerState> {
        if !matches!(self.phase, Phase::Ready | Phase::Idle) {
            return None;
        }
        self.phase = Phase::Busy;
        Some(WorkerState::Busy)
    }

    pub(crate) fn idle(&mut self) -> Option<WorkerState> {
        if self.phase != Phase::Busy {
            return None;
        }
        self.phase = Phase::Idle;
        Some(WorkerState::Idle)
    }

    pub(crate) fn drain(&mut self) -> Option<WorkerState> {
        if matches!(
            self.phase,
            Phase::New | Phase::Draining | Phase::Crashed | Phase::Done
        ) {
            return None;
        }
        self.phase = Phase::Draining;
        Some(WorkerState::Drain)
    }

    pub(crate) fn crash(&mut self) -> Option<WorkerState> {
        if matches!(
            self.phase,
            Phase::New | Phase::Draining | Phase::Crashed | Phase::Done
        ) {
            return None;
        }
        self.phase = Phase::Crashed;
        Some(WorkerState::Crash)
    }

    pub(crate) fn crash_before_reap(&mut self) -> Option<WorkerState> {
        if matches!(self.phase, Phase::Draining | Phase::Crashed | Phase::Done) {
            return None;
        }
        self.phase = Phase::Crashed;
        Some(WorkerState::Crash)
    }

    pub(crate) fn reaped(&mut self, clean: bool) -> Option<WorkerState> {
        if matches!(self.phase, Phase::New | Phase::Done) {
            return None;
        }
        let clean = clean && self.phase == Phase::Draining;
        self.phase = Phase::Done;
        Some(WorkerState::Reap { clean })
    }

    pub(crate) const fn kind(&self) -> WorkerKind {
        self.kind
    }

    pub(crate) const fn worker(&self) -> u64 {
        self.worker
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/src/client/lifecycle.rs"]
mod tests;
