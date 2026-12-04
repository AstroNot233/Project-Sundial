// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use axlauncher_network_spi::{ByteRange, Network};
use axlauncher_storage::AtomicFile;

use crate::retry::WaitBudget;
use crate::stage::Stage;
use crate::transfer::{RangeValidator, Transfer, TransferError};

mod download;
mod schedule;
mod segments;

use download::RangePolicy;
use schedule::Schedule;

pub(crate) const MIN_RANGE_BYTES: u64 = 16 * 1024;
const RANGE_THRESHOLD: u64 = 4 * 1024 * 1024;
const PROBE: ByteRange = ByteRange { start: 0, end: 1 };

#[derive(Default)]
pub(crate) enum TransferMode {
    #[default]
    Discover,
    Ranged(u64),
    Paused(Box<RangeProgress>),
    Whole,
}

pub(crate) struct FileTransfer<'a, 'resources, Net> {
    pub(crate) transfer: &'a Transfer<'resources, Net>,
    pub(crate) parallelism: usize,
    pub(crate) min_split: u64,
    pub(crate) has_digest: bool,
    pub(crate) probe_unknown: bool,
    pub(crate) written: &'a Arc<AtomicU64>,
}

impl<Net: Network> FileTransfer<'_, '_, Net> {
    pub(crate) async fn run(
        &self,
        destination: &Path,
        size: Option<u64>,
        staging: &mut AtomicFile,
        mode: &mut TransferMode,
        wait: &mut WaitBudget,
    ) -> Result<(), TransferError> {
        let stage = Stage::new(staging, self.written)?;
        if matches!(mode, TransferMode::Whole) {
            return self.transfer.open_whole(&stage, self.is_recovery()).await;
        }
        let attempt = self.run_ranges(size, &stage, mode, wait).await;
        stage.drain().await;
        drop(stage);
        if !matches!(attempt, Err(TransferError::RangeUnavailable)) {
            return attempt;
        }
        *mode = TransferMode::Whole;
        self.written.store(0, Ordering::Relaxed);
        *staging = Stage::create(destination).await?;
        let stage = Stage::new(staging, self.written)?;
        self.transfer.open_whole(&stage, false).await
    }

    async fn run_ranges(
        &self,
        size: Option<u64>,
        stage: &Stage,
        mode: &mut TransferMode,
        wait: &mut WaitBudget,
    ) -> Result<(), TransferError> {
        if let TransferMode::Paused(progress) = mode {
            let total = progress.source.total;
            let result = self.continue_ranges(stage, progress, wait).await;
            return restore_mode(mode, total, result);
        }
        if let TransferMode::Ranged(total) = *mode {
            return self
                .ranged(stage, total, mode, wait, self.is_recovery())
                .await;
        }
        if let Some(total) = size.filter(|&total| total >= self.range_threshold()) {
            *mode = TransferMode::Ranged(total);
            return self
                .ranged(stage, total, mode, wait, self.is_recovery())
                .await;
        }
        if size.is_none() && self.probe_unknown && self.parallelism > 1 {
            return self.probe(stage, mode, wait).await;
        }
        *mode = TransferMode::Whole;
        self.transfer.open_whole(stage, self.is_recovery()).await
    }

    async fn probe(
        &self,
        stage: &Stage,
        mode: &mut TransferMode,
        wait: &mut WaitBudget,
    ) -> Result<(), TransferError> {
        let connection = self
            .transfer
            .open_for_range(PROBE, None, self.is_recovery(), None)
            .await?;
        let Some(range) = connection.response.range else {
            *mode = TransferMode::Whole;
            return self.transfer.whole(connection, stage).await;
        };
        if range.interval != PROBE
            || range.total < self.range_threshold()
            || (!self.has_digest
                && RangeValidator::from_response(&connection.response, false).is_none())
        {
            return Err(TransferError::RangeUnavailable);
        }
        drop(connection);
        *mode = TransferMode::Ranged(range.total);
        self.ranged(stage, range.total, mode, wait, false).await
    }

    async fn ranged(
        &self,
        stage: &Stage,
        total: u64,
        mode: &mut TransferMode,
        wait: &mut WaitBudget,
        recovery: bool,
    ) -> Result<(), TransferError> {
        if let Some(share) = self.transfer.share {
            share.set_remaining(Some(total));
        }
        let interval = ByteRange {
            start: 0,
            end: total,
        };
        let connection = self
            .transfer
            .open_for_range(interval, None, recovery, None)
            .await?;
        let Some(range) = connection.response.range else {
            *mode = TransferMode::Whole;
            return self.transfer.whole(connection, stage).await;
        };
        let validator = RangeValidator::from_response(&connection.response, self.has_digest);
        if range.interval != interval
            || range.total != total
            || (!self.has_digest && validator.is_none())
        {
            return Err(TransferError::RangeUnavailable);
        }
        let source = RangeSource { total, validator };
        let mut progress = RangeProgress {
            source,
            work: Schedule::default(),
        };
        let result = download::download(
            self.transfer,
            self.range_policy(),
            stage,
            &mut progress,
            Some((interval, connection)),
            wait,
        )
        .await;
        if result.as_ref().is_err_and(TransferError::origin_throttle) {
            *mode = TransferMode::Paused(Box::new(progress));
        }
        result
    }

    async fn continue_ranges(
        &self,
        stage: &Stage,
        progress: &mut RangeProgress,
        wait: &mut WaitBudget,
    ) -> Result<(), TransferError> {
        if let Some(share) = self.transfer.share {
            share.set_remaining(Some(progress.work.unwritten()));
        }
        download::download::<Net, Option<bytes::Bytes>>(
            self.transfer,
            self.range_policy(),
            stage,
            progress,
            None,
            wait,
        )
        .await
    }

    fn is_recovery(&self) -> bool {
        self.transfer.attempts.request_count() != 0
    }

    fn range_threshold(&self) -> u64 {
        if self.transfer.share.is_some() {
            2 * MIN_RANGE_BYTES
        } else {
            RANGE_THRESHOLD
        }
    }

    fn range_policy(&self) -> RangePolicy {
        RangePolicy {
            parallelism: self.parallelism,
            min_split: self.min_split,
        }
    }
}

struct RangeSource {
    total: u64,
    validator: Option<RangeValidator>,
}

pub(crate) struct RangeProgress {
    source: RangeSource,
    work: Schedule,
}

fn restore_mode(
    mode: &mut TransferMode,
    total: u64,
    result: Result<(), TransferError>,
) -> Result<(), TransferError> {
    if !result.as_ref().is_err_and(TransferError::origin_throttle) {
        *mode = TransferMode::Ranged(total);
    }
    result
}
