// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Narrow downloader capability for a desktop task stage.

use std::sync::Arc;

use axlauncher_download_spi::{
    DownloadFailure, DownloadJob, DownloadOutcome, ExtraDigest, FileDownloader, MissingFile,
};
use axlauncher_worker::downloads::{Downloads, TransferProgress};
use futures::Stream;

#[derive(Clone)]
pub struct StageDownloader(Downloads);

impl StageDownloader {
    pub(super) fn new(downloads: Downloads, progress: Option<Arc<TransferProgress>>) -> Self {
        Self(match progress {
            Some(progress) => downloads.with_progress(progress),
            None => downloads,
        })
    }

    pub(in crate::desktop) fn into_worker(self) -> Downloads {
        self.0
    }

    pub(in crate::desktop) fn with_cancellation(
        self,
        cancel: axlauncher_worker::Cancellation,
    ) -> Self {
        Self(self.0.with_cancellation(cancel))
    }

    pub fn hold(&self) -> impl Send + use<> {
        self.0.hold()
    }
}

impl FileDownloader for StageDownloader {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        digest: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        self.0.download(job, digest).await
    }

    fn batch<'a>(
        &'a self,
        files: &'a [MissingFile],
        concurrency: usize,
    ) -> impl Stream<Item = DownloadOutcome> + 'a {
        self.0.batch(files, concurrency)
    }
}
