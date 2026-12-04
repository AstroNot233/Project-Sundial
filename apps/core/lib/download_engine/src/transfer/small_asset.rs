// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Verifies a bounded Minecraft asset in memory before staging it on disk.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use axlauncher_download_spi::{DownloadJob, DownloadMode};
use axlauncher_network_spi::{DownloadBody, Network};
use axlauncher_storage::AtomicFile;

use super::{Transfer, TransferError};
use crate::blocking::blocking;
use crate::resources::BUFFER_BYTES;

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
        let mut connection = self
            .open(None, self.attempts.request_count() != 0, None)
            .await?;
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
        let buffer = self.resources.buffers.acquire().await;
        let bytes = self
            .read_asset(&mut connection.response.body, &asset, received)
            .await?;
        drop(connection);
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
