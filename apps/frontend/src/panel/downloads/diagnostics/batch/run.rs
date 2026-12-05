// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Runs a diagnostic batch with the shared file downloader.

use axlauncher_core::desktop::downloads::Cancellation;
use axlauncher_core::download_spi::{DownloadOutcome, FileDownloader, MissingFile};
use axlauncher_core::storage::{DataDir, ManagedFile};
use futures::StreamExt;
use tokio::sync::mpsc;

use super::{BatchReport, Link};

pub(super) fn run_batch(
    data: &DataDir,
    links: Vec<Link>,
    downloader: &impl FileDownloader,
    concurrency: usize,
    cancellation: Cancellation,
    report: mpsc::UnboundedSender<DownloadOutcome>,
) -> Result<BatchReport, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    let directory = data
        .new_download_debug_batch()
        .map_err(|error| format!("Cannot create the batch output directory: {error}"))?;
    let files: Vec<_> = links
        .into_iter()
        .map(|link| MissingFile {
            mode: axlauncher_core::download_spi::DownloadMode::Batch,
            url: link.url,
            path: ManagedFile::DownloadBatchOutput(link.line).path(&directory),
            sha1: None,
            digest: None,
            sha1_alternatives: Vec::new(),
            size: None,
        })
        .collect();
    let (cancelled, failed) = runtime.block_on(transfer_batch(
        &files,
        downloader,
        concurrency,
        cancellation,
        report,
    ))?;
    Ok(BatchReport {
        directory,
        cancelled,
        failed,
    })
}

async fn transfer_batch(
    files: &[MissingFile],
    downloader: &impl FileDownloader,
    concurrency: usize,
    cancellation: Cancellation,
    report: mpsc::UnboundedSender<DownloadOutcome>,
) -> Result<(bool, bool), String> {
    let downloads = downloader
        .batch(files, concurrency)
        .take_until(cancellation.cancelled());
    let mut downloads = std::pin::pin!(downloads);
    let mut processed = 0;
    let mut failed = false;
    while let Some(outcome) = downloads.next().await {
        failed |= outcome.result.is_err();
        if report.send(outcome).is_err() {
            return Ok((true, failed));
        }
        processed += 1;
    }
    Ok((processed < files.len(), failed))
}
