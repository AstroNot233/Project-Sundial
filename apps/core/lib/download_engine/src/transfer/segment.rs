// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use axlauncher_network_spi::{ByteRange, FetchError};
use tokio::time::Instant;

use super::TransferError;

pub(crate) struct CopyResult {
    pub(crate) end: u64,
    pub(crate) limit: u64,
    pub(crate) dispatched: bool,
    pub(crate) result: Result<(), TransferError>,
}

pub(crate) struct SegmentActivity {
    start: u64,
    pub(super) written: Arc<AtomicU64>,
    reserved: AtomicU64,
    end: AtomicU64,
    requested: OnceLock<u64>,
    dispatched: OnceLock<Instant>,
    closed: AtomicBool,
}

impl SegmentActivity {
    pub(crate) fn new(interval: ByteRange, opened: bool) -> Self {
        let activity = Self {
            start: interval.start,
            written: Arc::new(AtomicU64::new(interval.start)),
            reserved: AtomicU64::new(interval.start),
            end: AtomicU64::new(interval.end),
            requested: OnceLock::new(),
            dispatched: OnceLock::new(),
            closed: AtomicBool::new(false),
        };
        if opened {
            activity.request();
            activity.mark_dispatched();
        }
        activity
    }

    pub(super) fn whole() -> Self {
        Self::new(
            ByteRange {
                start: 0,
                end: u64::MAX,
            },
            true,
        )
    }

    pub(super) fn request(&self) -> ByteRange {
        ByteRange {
            start: self.start,
            end: *self.requested.get_or_init(|| self.end.load(Relaxed)),
        }
    }

    pub(super) fn mark_dispatched(&self) {
        self.dispatched.get_or_init(Instant::now);
    }

    pub(super) fn reserve(&self, pos: u64, len: usize) -> Option<usize> {
        let take = (len as u64).min(self.end.load(Relaxed).saturating_sub(pos));
        if take == 0 {
            return None;
        }
        self.reserved.store(pos + take, Relaxed);
        Some(take as usize)
    }

    pub(super) fn reached(&self, pos: u64) -> bool {
        let end = self.end.load(Relaxed);
        end < self.request().end && pos >= end
    }

    pub(super) fn ended(&self, pos: u64) -> Result<(), TransferError> {
        if pos != self.end.load(Relaxed) {
            return Err(TransferError::Body(FetchError::Retryable(
                "download ended before the declared length".into(),
            )));
        }
        Ok(())
    }

    pub(super) fn exceeds_request(&self, pos: u64, len: u64) -> bool {
        len > self.request().end.saturating_sub(pos)
    }

    #[cfg(test)]
    pub(crate) fn record_written_for_test(&self, end: u64) {
        assert!(
            self.reserve(self.start, (end - self.start) as usize)
                .is_some()
        );
        self.written.store(end, Relaxed);
    }

    pub(crate) fn remaining(&self) -> ByteRange {
        ByteRange {
            start: self.reserved.load(Relaxed),
            end: self.end.load(Relaxed),
        }
    }

    pub(crate) fn unwritten(&self) -> u64 {
        self.end.load(Relaxed) - self.written.load(Relaxed)
    }

    pub(crate) fn speed(&self, now: Instant) -> Option<f64> {
        let elapsed = now
            .saturating_duration_since(*self.dispatched.get()?)
            .as_secs_f64();
        let written = self.written.load(Relaxed) - self.start;
        (elapsed > 0.0 && written > 0).then(|| written as f64 / elapsed)
    }

    pub(crate) fn split(&self, cut: u64) -> Option<ByteRange> {
        let end = self
            .end
            .try_update(Relaxed, Relaxed, |end| {
                (!self.closed.load(Relaxed) && cut > self.reserved.load(Relaxed) && cut < end)
                    .then_some(cut)
            })
            .ok()?;
        Some(ByteRange { start: cut, end })
    }

    pub(crate) fn finish(&self, result: Result<(), TransferError>) -> CopyResult {
        self.closed.store(true, Relaxed);
        CopyResult {
            end: self.written.load(Relaxed),
            limit: self.end.load(Relaxed),
            dispatched: self.dispatched.get().is_some(),
            result,
        }
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/lib/download_engine/src/transfer/segment.rs"]
mod tests;
