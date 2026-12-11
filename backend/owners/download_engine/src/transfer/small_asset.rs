// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Verifies a bounded Minecraft asset in memory before staging it on disk.
//!
//! An admitted asset request that stalls gets a second request on another
//! connection, and either attempt gives up after a short deadline. Neither
//! applies under a shared speed cap, where a slow transfer is expected.

use std::io::Write;
use std::path::Path;
use std::pin::pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axlauncher_download_spi::{DownloadJob, DownloadMode};
use axlauncher_network_spi::{DownloadBody, FetchError, Network};
use axlauncher_storage::AtomicFile;
use futures::future::{Either, select};

use super::{Admission, Transfer, TransferError};
use crate::blocking::blocking;
use crate::resources::{BUFFER_BYTES, Lease};

type BufferedBytes = (Vec<u8>, Lease);

/// Most assets finish well under a second; a request this late has likely stalled.
const HEDGE_DELAY: Duration = Duration::from_secs(2);
/// The time an admitted attempt may take, excluding its wait for connection capacity.
const ATTEMPT_DEADLINE: Duration = Duration::from_secs(8);

pub(crate) struct SmallAsset<'a> {
    destination: &'a Path,
    sha1: &'a str,
    size: usize,
}

impl<'a> SmallAsset<'a> {
    pub(crate) fn for_job(job: DownloadJob<'a>) -> Option<Self> {
        if job.mode != DownloadMode::MinecraftAsset || !job.sha1_alternatives.is_empty() {
            return None;
        }
        let size = usize::try_from(job.size?).ok()?;
        (size <= BUFFER_BYTES).then_some(Self {
            destination: job.destination,
            sha1: job.sha1?,
            size,
        })
    }

    fn integrity_error(&self, reason: &str) -> TransferError {
        TransferError::IntegrityMismatch(format!("{reason} for {}", self.destination.display()))
    }

    fn require_size(&self, matches: bool) -> Result<(), TransferError> {
        matches
            .then_some(())
            .ok_or_else(|| self.integrity_error("size mismatch"))
    }
}

impl<Net: Network> Transfer<'_, Net> {
    pub(crate) async fn buffered_asset(
        &self,
        asset: SmallAsset<'_>,
        received: &AtomicU64,
    ) -> Result<AtomicFile, TransferError> {
        let admission = self.admit(self.attempts.request_count() != 0, None).await?;
        let buffer = self.resources.buffers.acquire().await;
        let (bytes, buffer) = if self.hedges_allowed() {
            self.hedged_asset(admission, buffer, &asset, received)
                .await?
        } else {
            self.receive_asset(admission, buffer, &asset, received)
                .await?
        };
        received.store(bytes.len() as u64, Ordering::Relaxed);
        let destination = asset.destination.to_owned();
        blocking(move || {
            let _buffer = buffer;
            let mut staging = AtomicFile::new(&destination)?;
            staging.file().write_all(&bytes)?;
            Ok(staging)
        })
        .await
        .map_err(TransferError::Disk)
    }

    /// Timers need a Tokio runtime; a successful transfer also runs without one.
    fn hedges_allowed(&self) -> bool {
        !self.resources.bandwidth.is_limited() && tokio::runtime::Handle::try_current().is_ok()
    }

    async fn hedged_asset(
        &self,
        admission: Admission<'_>,
        buffer: Lease,
        asset: &SmallAsset<'_>,
        received: &AtomicU64,
    ) -> Result<BufferedBytes, TransferError> {
        let mut primary = pin!(within_deadline(
            self.receive_asset(admission, buffer, asset, received)
        ));
        tokio::select! {
            biased;
            result = &mut primary => return result,
            () = tokio::time::sleep(HEDGE_DELAY) => {}
        }
        let Some(_hedge) = self.resources.hedges.try_lease() else {
            return primary.await;
        };
        let backup = pin!(self.backup_asset(asset));
        match select(primary, backup).await {
            Either::Left((Ok(bytes), _)) | Either::Right((Some(bytes), _)) => Ok(bytes),
            Either::Left((Err(error), backup)) => backup.await.ok_or(error),
            Either::Right((None, primary)) => primary.await,
        }
    }

    /// A duplicate request that does not report progress or use a recovery.
    async fn backup_asset(&self, asset: &SmallAsset<'_>) -> Option<BufferedBytes> {
        let admission = self.admit(false, None).await.ok()?;
        // Only run a duplicate if the primary can keep its buffer.
        let buffer = self.resources.buffers.try_lease()?;
        within_deadline(self.receive_asset(admission, buffer, asset, &AtomicU64::default()))
            .await
            .ok()
    }

    async fn receive_asset(
        &self,
        admission: Admission<'_>,
        buffer: Lease,
        asset: &SmallAsset<'_>,
        received: &AtomicU64,
    ) -> Result<BufferedBytes, TransferError> {
        let mut connection = self.dispatch(admission, None).await?;
        if connection.response.range.is_some() {
            return Err(TransferError::Invalid(
                "unsolicited partial download".into(),
            ));
        }
        asset.require_size(
            connection
                .response
                .length
                .is_none_or(|length| length == asset.size as u64),
        )?;
        let bytes = self
            .read_asset(&mut connection.response.body, asset, received)
            .await?;
        Ok((bytes, buffer))
    }

    async fn read_asset(
        &self,
        body: &mut impl DownloadBody,
        asset: &SmallAsset<'_>,
        received: &AtomicU64,
    ) -> Result<Vec<u8>, TransferError> {
        let mut bytes = Vec::with_capacity(asset.size);
        while let Some(chunk) = body.next_chunk().await.map_err(TransferError::Body)? {
            self.resources
                .bytes_received
                .fetch_add(chunk.len() as u64, Ordering::Relaxed);
            asset.require_size(chunk.len() <= asset.size - bytes.len())?;
            self.resources.bandwidth.acquire(chunk.len()).await;
            bytes.extend_from_slice(&chunk);
            received.store(bytes.len() as u64, Ordering::Relaxed);
        }
        asset.require_size(bytes.len() == asset.size)?;
        if !axlauncher_network::verify(&bytes, asset.sha1) {
            return Err(asset.integrity_error("SHA-1 mismatch"));
        }
        Ok(bytes)
    }
}

async fn within_deadline(
    attempt: impl Future<Output = Result<BufferedBytes, TransferError>>,
) -> Result<BufferedBytes, TransferError> {
    tokio::time::timeout(ATTEMPT_DEADLINE, attempt)
        .await
        .unwrap_or_else(|_| {
            Err(TransferError::Body(FetchError::Retryable(
                "asset transfer timed out".into(),
            )))
        })
}
