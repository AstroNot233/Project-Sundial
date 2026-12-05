// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Counts the transfer requests attributed to one download stage.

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
    in_flight: u64,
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
        ProgressSnapshot {
            expected_files: progress.planned_files.max(progress.requested_files),
            expected_bytes: progress.planned_bytes.max(progress.requested_bytes),
            done: progress
                .done
                .max(progress.observed.saturating_sub(progress.failed)),
            failed: progress.failed,
            received: progress.received.saturating_add(progress.in_flight),
        }
    }

    pub(super) fn begin(self: &Arc<Self>, size: Option<u64>) -> Record {
        let mut progress = self.lock();
        progress.requested_files = progress.requested_files.saturating_add(1);
        progress.requested_bytes = progress
            .requested_bytes
            .saturating_add(size.unwrap_or_default());
        Record {
            progress: Arc::clone(self),
            size,
            sampled: 0,
        }
    }
}

pub(crate) struct Record {
    progress: Arc<TransferProgress>,
    size: Option<u64>,
    sampled: u64,
}

impl Record {
    pub(crate) fn update(&mut self, bytes: u64) {
        let mut progress = self.progress.lock();
        let latest = self.size.map_or(bytes, |size| bytes.min(size));
        progress.in_flight = progress
            .in_flight
            .saturating_sub(self.sampled)
            .saturating_add(latest);
        self.sampled = latest;
    }

    pub(crate) fn finish(mut self, success: bool) {
        let mut progress = self.progress.lock();
        progress.in_flight = progress.in_flight.saturating_sub(self.sampled);
        let bytes = std::mem::take(&mut self.sampled);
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
        if self.sampled != 0 {
            self.update(0);
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/workers/host/src/downloads/progress.rs"]
mod tests;
