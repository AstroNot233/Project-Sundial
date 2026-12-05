use std::collections::VecDeque;
use std::num::NonZeroU8;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::mpsc::{self, Receiver, Sender, error::TrySendError};

use crate::contract::EventMetadata;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CallbackStage {
    Pre,
    Handler,
    Post,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventDecision {
    Allowed,
    Vetoed,
    Cancelled,
}

/// Result available to every post-hook for the same event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchOutcome {
    pub decision: EventDecision,
    pub stopped_by: Option<&'static str>,
    pub successful_handlers: usize,
    pub failed_handlers: usize,
    pub failed_pre_hooks: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchReport {
    pub outcome: DispatchOutcome,
    pub failed_post_hooks: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PublishRejection {
    #[error("event bus is closed")]
    Closed,
    #[error("scope queue is full")]
    ScopeFull,
    #[error("active scope limit reached")]
    ActiveScopesFull,
    #[error("event id is already in flight or in the deduplication window")]
    Duplicate,
    #[error("event scope differs from its reserved scope")]
    ReservationScope,
    #[error("event id differs from its reservation")]
    ReservationIdentity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    Retryable,
    Permanent,
    TimedOut,
    Panicked,
}

/// The bounded result of one callback attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackCompletion {
    Completed,
    Vetoed,
    Cancelled,
    Stopped,
    Failed(FailureKind),
}

/// Timing and result for one pre-hook, handler or post-hook invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallbackObservation {
    pub completion: CallbackCompletion,
    pub elapsed: Duration,
    pub attempt: Option<NonZeroU8>,
    pub will_retry: bool,
}

/// A credential-free snapshot of the bus queues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueStats {
    pub queued: usize,
    pub active_scopes: usize,
}

/// Receives bus-level observations without changing dispatch semantics.
///
/// Implementations must be fast and must not publish into this bus. A panic is
/// isolated by the bus and cannot change an event's outcome.
pub trait BusObserver: Send + Sync + 'static {
    fn admitted(&self, _event: EventMetadata, _queue: QueueStats) {}

    fn rejected(&self, _event: EventMetadata, _reason: PublishRejection) {}

    fn dispatched(&self, _event: EventMetadata, _report: DispatchReport, _elapsed: Duration) {}

    fn interrupted(&self, _event: EventMetadata) {}
}

/// Receives per-callback timing and outcomes for one registration.
pub trait CallbackObserver: Send + Sync + 'static {
    fn started(&self, _event: EventMetadata, _stage: CallbackStage, _callback: &'static str) {}

    fn finished(
        &self,
        _event: EventMetadata,
        _stage: CallbackStage,
        _callback: &'static str,
        _observation: CallbackObservation,
    ) {
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallbackFailure {
    pub stage: CallbackStage,
    pub callback: &'static str,
    pub attempt: NonZeroU8,
    pub kind: FailureKind,
    pub will_retry: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceOutcome {
    Rejected(PublishRejection),
    CallbackFailed(CallbackFailure),
    Dispatched(DispatchReport),
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceRecord {
    pub event: EventMetadata,
    pub outcome: TraceOutcome,
}

/// A bounded stream of failures independent of the recent event trace.
pub struct Diagnostics {
    receiver: Receiver<TraceRecord>,
    missed: Arc<AtomicUsize>,
}

impl Diagnostics {
    pub async fn recv(&mut self) -> Option<TraceRecord> {
        self.receiver.recv().await
    }

    /// Failure records omitted when the diagnostic stream was full.
    pub fn missed(&self) -> usize {
        self.missed.load(Ordering::Relaxed)
    }
}

pub(crate) struct DiagnosticSender {
    sender: Sender<TraceRecord>,
    missed: Arc<AtomicUsize>,
}

impl DiagnosticSender {
    pub(crate) fn new(capacity: usize) -> (Self, Diagnostics) {
        let (sender, receiver) = mpsc::channel(capacity.min(tokio::sync::Semaphore::MAX_PERMITS));
        let missed = Arc::new(AtomicUsize::new(0));
        (
            Self {
                sender,
                missed: Arc::clone(&missed),
            },
            Diagnostics { receiver, missed },
        )
    }

    fn report(&self, record: TraceRecord) {
        if matches!(self.sender.try_send(record), Err(TrySendError::Full(_))) {
            self.missed.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl TraceOutcome {
    fn is_failure(self) -> bool {
        matches!(
            self,
            Self::CallbackFailed(_)
                | Self::Interrupted
                | Self::Rejected(PublishRejection::ScopeFull | PublishRejection::ActiveScopesFull)
        )
    }
}

pub(crate) struct Trace {
    capacity: usize,
    state: Mutex<TraceState>,
}

struct TraceState {
    records: VecDeque<TraceRecord>,
    diagnostics: Option<DiagnosticSender>,
}

impl Trace {
    pub(crate) fn new(capacity: usize, diagnostics: Option<DiagnosticSender>) -> Self {
        Self {
            capacity,
            state: Mutex::new(TraceState {
                records: VecDeque::new(),
                diagnostics,
            }),
        }
    }

    pub(crate) fn record(&self, event: EventMetadata, outcome: TraceOutcome) {
        let record = TraceRecord { event, outcome };
        let mut state = self.state.lock().expect("trace mutex");
        if state.records.len() == self.capacity {
            state.records.pop_front();
        }
        state.records.push_back(record);
        if outcome.is_failure()
            && let Some(diagnostics) = &state.diagnostics
        {
            diagnostics.report(record);
        }
    }

    pub(crate) fn snapshot(&self) -> Vec<TraceRecord> {
        self.state
            .lock()
            .expect("trace mutex")
            .records
            .iter()
            .copied()
            .collect()
    }

    pub(crate) fn finish_diagnostics(&self) {
        drop(self.state.lock().expect("trace mutex").diagnostics.take());
    }
}
