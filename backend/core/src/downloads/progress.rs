// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Counts the transfer requests attributed to one download stage.
//!
//! Each transfer writes its received bytes into an atomic counter the engine
//! updates directly. A snapshot sums the live counters on demand, so progress
//! costs no timer or message per file.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct ProgressSnapshot {
    pub expected_files: usize,
    pub done: usize,
    pub failed: usize,
    pub expected_bytes: u64,
    pub received: u64,
}

#[derive(Default)]
pub struct TransferProgress(Mutex<Progress>);

#[derive(Default)]
struct Progress {
    planned_files: usize,
    planned_bytes: u64,
    observed: usize,
    requested_files: usize,
    requested_bytes: u64,
    done: usize,
    failed: usize,
    received: u64,
    next: u64,
    active: HashMap<u64, Live>,
}

struct Live {
    written: Arc<AtomicU64>,
    size: Option<u64>,
}

impl Live {
    fn bytes(&self) -> u64 {
        let written = self.written.load(Ordering::Relaxed);
        self.size.map_or(written, |size| written.min(size))
    }
}

impl TransferProgress {
    fn lock(&self) -> MutexGuard<'_, Progress> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_expected(&self, files: usize, bytes: u64) {
        let mut progress = self.lock();
        progress.planned_files = progress.planned_files.max(files);
        progress.planned_bytes = progress.planned_bytes.max(bytes);
    }

    pub fn observe_processed(&self, processed: usize, total: usize) {
        let mut progress = self.lock();
        progress.observed = progress.observed.max(processed);
        progress.planned_files = progress.planned_files.max(total);
    }

    pub fn snapshot(&self) -> ProgressSnapshot {
        let progress = self.lock();
        let in_flight = progress.active.values().map(Live::bytes).sum::<u64>();
        ProgressSnapshot {
            expected_files: progress.planned_files.max(progress.requested_files),
            expected_bytes: progress.planned_bytes.max(progress.requested_bytes),
            done: progress
                .done
                .max(progress.observed.saturating_sub(progress.failed)),
            failed: progress.failed,
            received: progress.received.saturating_add(in_flight),
        }
    }

    pub(super) fn begin(self: &Arc<Self>, size: Option<u64>) -> Record {
        let mut progress = self.lock();
        progress.requested_files = progress.requested_files.saturating_add(1);
        progress.requested_bytes = progress
            .requested_bytes
            .saturating_add(size.unwrap_or_default());
        let id = progress.next;
        progress.next = progress.next.wrapping_add(1);
        let written = Arc::new(AtomicU64::new(0));
        progress.active.insert(
            id,
            Live {
                written: Arc::clone(&written),
                size,
            },
        );
        Record {
            progress: Arc::clone(self),
            id,
            written,
            finished: false,
        }
    }
}

/// One transfer's live byte counter inside a stage's progress.
pub(super) struct Record {
    progress: Arc<TransferProgress>,
    id: u64,
    written: Arc<AtomicU64>,
    finished: bool,
}

impl Record {
    /// The counter the engine advances as bytes arrive.
    pub(super) fn written(&self) -> &Arc<AtomicU64> {
        &self.written
    }

    pub(super) fn finish(mut self, success: bool) {
        self.finished = true;
        let mut progress = self.progress.lock();
        let bytes = progress
            .active
            .remove(&self.id)
            .map_or(0, |live| live.bytes());
        if success {
            progress.done += 1;
            progress.received = progress.received.saturating_add(bytes);
        } else {
            progress.failed += 1;
        }
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        if !self.finished {
            self.progress.lock().active.remove(&self.id);
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/downloads/progress.rs"]
mod tests;
