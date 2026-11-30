// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use axlauncher_network_spi::ByteRange;

use crate::retry::{Attempts, Delay, WaitBudget};
use crate::transfer::{CopyResult, TransferError};

pub(super) struct Work {
    interval: ByteRange,
    failure: Option<TransferError>,
}

impl Work {
    pub(super) fn fresh(interval: ByteRange) -> Self {
        Self {
            interval,
            failure: None,
        }
    }

    pub(super) fn interval(&self) -> ByteRange {
        self.interval
    }

    pub(super) fn is_recovery(&self) -> bool {
        self.failure.is_some()
    }

    fn wait_exceeded(self) -> TransferError {
        match self.failure {
            Some(error) => TransferError::RangeWaitExceeded(Box::new(error)),
            None => TransferError::RetryWaitExceeded,
        }
    }

    fn attempts_exceeded(self) -> TransferError {
        match self.failure {
            Some(error) => TransferError::RangeRecoveryExhausted(Box::new(error)),
            None => TransferError::RecoveryExhausted,
        }
    }
}

struct Pending {
    work: Work,
    delay: Delay,
}

#[derive(Default)]
pub(super) struct Schedule {
    pending: Vec<Pending>,
}

impl Schedule {
    pub(super) fn next(&mut self) -> Option<Work> {
        let index = self
            .pending
            .iter()
            .position(|pending| pending.delay.remaining().is_zero())?;
        Some(self.pending.swap_remove(index).work)
    }

    fn earliest(&self) -> Option<usize> {
        self.pending
            .iter()
            .enumerate()
            .min_by_key(|(_, pending)| pending.delay.remaining())
            .map(|(index, _)| index)
    }

    pub(super) fn next_delay(&self) -> Option<Duration> {
        self.earliest()
            .map(|index| self.pending[index].delay.remaining())
    }

    pub(super) async fn wait_next(&mut self, wait: &mut WaitBudget) -> Result<bool, TransferError> {
        let Some(index) = self.earliest() else {
            return Ok(false);
        };
        let delay = self.pending[index].delay.remaining();
        if !wait.allows(delay) {
            let failed = self.pending.swap_remove(index);
            return Err(failed.work.wait_exceeded());
        }
        wait.wait(delay).await;
        Ok(true)
    }

    pub(super) fn unwritten(&self) -> u64 {
        self.pending
            .iter()
            .map(|pending| {
                let interval = pending.work.interval;
                interval.end - interval.start
            })
            .sum()
    }

    pub(super) fn completed(
        &mut self,
        attempts: &Attempts,
        mut work: Work,
        result: CopyResult,
        cooldown: &mut Option<TransferError>,
    ) -> Result<(), TransferError> {
        let Err(error) = result.result else {
            return Ok(());
        };
        if matches!(error, TransferError::RecoveryExhausted) {
            return Err(work.attempts_exceeded());
        }
        work.interval = ByteRange {
            start: result.end,
            end: result.limit,
        };
        if error.origin_throttle() {
            self.pause(work, error, result.dispatched, cooldown);
            return Ok(());
        }
        if !error.retryable() {
            return Err(error);
        }
        if result.end < result.limit {
            let delay = attempts.backoff(error.retry_hint());
            work.failure = Some(error);
            self.requeue(Pending { work, delay });
        }
        Ok(())
    }

    fn pause(
        &mut self,
        mut work: Work,
        error: TransferError,
        dispatched: bool,
        cooldown: &mut Option<TransferError>,
    ) {
        if dispatched {
            work.failure = error.throttle_status().map(TransferError::CoolingDown);
        }
        cooldown.get_or_insert(error);
        if work.interval.start < work.interval.end {
            self.requeue(Pending {
                work,
                delay: Delay::new(Duration::ZERO),
            });
        }
    }

    fn requeue(&mut self, mut pending: Pending) {
        while let Some(index) = self.pending.iter().position(|other| pending.merge(other)) {
            self.pending.swap_remove(index);
        }
        self.pending.push(pending);
    }
}

impl Pending {
    fn merge(&mut self, other: &Self) -> bool {
        let left = self.work.interval;
        let right = other.work.interval;
        if !self.work.is_recovery()
            || !other.work.is_recovery()
            || (left.end != right.start && right.end != left.start)
        {
            return false;
        }
        self.work.interval = ByteRange {
            start: left.start.min(right.start),
            end: left.end.max(right.end),
        };
        if self.delay.remaining() < other.delay.remaining() {
            self.delay = other.delay;
        }
        true
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/lib/download_engine/src/ranges/schedule.rs"]
mod tests;
