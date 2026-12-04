// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Concurrent file downloads with digest verification and atomic writes.

use std::future::pending;

use axlauncher_download_spi::{DownloadFailure, ExtraDigest, FileDownloader};
use axlauncher_network_spi::Network;

mod blocking;
mod connections;
mod engine;
mod ranges;
mod resources;
mod retry;
mod stage;
mod transfer;
mod verify;
mod weighted;
#[cfg(feature = "worker")]
mod worker;

pub use axlauncher_download_spi::{DEFAULT_CONCURRENCY, DownloadJob, TransferStats};
pub use axlauncher_network_spi::DownloadProtocol;
pub use engine::{DownloadEngine, DownloadPolicy};

// Cargo Shear scans imports inside the crate but misses the mirrored tests.
#[cfg(test)]
use tempfile as test_tempfile;

/// In-process connection of a transfer engine and a network provider.
pub struct Direct<'a, Transport>(pub &'a Transport);

impl<Transport: Network> FileDownloader for Direct<'_, Transport> {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        digest: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        let verify = digest.map(verify::extra_digest);
        DownloadEngine::shared()
            .download_job(
                self.0,
                job,
                verify.as_ref(),
                pending(),
                || true,
                &std::sync::Arc::default(),
            )
            .await
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/download_engine/src/lib.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/download_engine/src/streaming.rs"]
mod streaming;

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/download_engine/src/lib/retry_tests.rs"]
mod retry_tests;

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/download_engine/src/lib/range_identity.rs"]
mod range_identity;

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/download_engine/src/lib/range_recovery.rs"]
mod range_recovery;

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/download_engine/src/lib/range_splitting.rs"]
mod range_splitting;

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/download_engine/src/lib/assets.rs"]
mod assets;

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/download_engine/src/lib/asset_ranges.rs"]
mod asset_ranges;
