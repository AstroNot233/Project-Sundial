use std::collections::VecDeque;
use std::num::NonZeroU8;
use std::sync::Mutex;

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    Retryable,
    Permanent,
    TimedOut,
    Panicked,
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

pub(crate) struct Trace {
    capacity: usize,
    records: Mutex<VecDeque<TraceRecord>>,
}

impl Trace {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            capacity,
            records: Mutex::new(VecDeque::new()),
        }
    }

    pub(crate) fn record(&self, event: EventMetadata, outcome: TraceOutcome) {
        let mut records = self.records.lock().expect("trace mutex");
        if records.len() == self.capacity {
            records.pop_front();
        }
        records.push_back(TraceRecord { event, outcome });
    }

    pub(crate) fn snapshot(&self) -> Vec<TraceRecord> {
        self.records
            .lock()
            .expect("trace mutex")
            .iter()
            .copied()
            .collect()
    }
}
