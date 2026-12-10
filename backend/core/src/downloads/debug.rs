//! Opt-in probes through the same task center and transfer worker as normal downloads.

use std::path::{Path, PathBuf};

use axlauncher_download_spi::{
    DEFAULT_CONCURRENCY, DownloadFailure, DownloadJob, DownloadMode, FileDownloader,
};
use axlauncher_network_spi::DownloadProtocol;
use axlauncher_storage::{DataDir, DataPath, ManagedFile};
use axlauncher_worker::Cancellation;
use futures::{StreamExt, stream};
use tokio::sync::mpsc;

use super::{
    DownloadCenter, DownloadOptions, DownloadTaskKind, DownloadsClosed, StageDownloader, StageKind,
    TaskId, TaskOutcome, TaskOwner,
};
use crate::desktop::{DesktopRuntime, data::DataRoot};

/// Connection telemetry for the developer panel, not the transfer protocol.
#[derive(Clone, Copy)]
pub struct ProbeStats {
    protocol: &'static str,
    active_connections: usize,
    connection_limit: usize,
    connections_per_file: usize,
}

impl ProbeStats {
    pub fn protocol(self) -> &'static str {
        self.protocol
    }

    pub fn active_connections(self) -> usize {
        self.active_connections
    }

    pub fn connection_limit(self) -> usize {
        self.connection_limit
    }

    pub fn connections_per_file(self) -> usize {
        self.connections_per_file
    }
}

pub fn stats() -> ProbeStats {
    let stats = axlauncher_worker::downloads::stats();
    ProbeStats {
        protocol: match stats.protocol {
            DownloadProtocol::Http2 => "HTTP/2",
            DownloadProtocol::Http1 => "HTTP/1.1",
            DownloadProtocol::Automatic => "Automatic HTTP",
        },
        active_connections: stats.active_connections,
        connection_limit: stats.connection_limit,
        connections_per_file: stats.connections_per_file,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("Download cancelled.")]
    Cancelled,
    #[error("{0}")]
    Failed(String),
}

impl From<DownloadFailure> for ProbeError {
    fn from(error: DownloadFailure) -> Self {
        match error {
            DownloadFailure::Cancelled => Self::Cancelled,
            other => Self::Failed(other.to_string()),
        }
    }
}

pub type BatchRowResult = (usize, Result<(), String>);

pub struct BatchReport {
    directory: PathBuf,
    cancelled: bool,
    failed: bool,
}

impl BatchReport {
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn cancelled(&self) -> bool {
        self.cancelled
    }
}

/// Registers a tracked single-file probe and returns its operation for a background task.
pub fn probe(
    center: &DownloadCenter,
    data: &DataRoot,
    options: &DownloadOptions,
    label: &str,
    url: String,
) -> Result<
    (
        TaskId,
        impl FnOnce() -> Result<PathBuf, ProbeError> + Send + use<>,
    ),
    DownloadsClosed,
> {
    let (owner, downloader) = begin(center, data, options, label, 1)?;
    let destination = data.0.path(DataPath::DownloadProbe).to_owned();
    let runtime = center.runtime();
    Ok((owner.id(), move || {
        let result = runtime
            .block_on(transfer(
                &downloader,
                &url,
                &destination,
                DownloadMode::Standalone,
            ))
            .map_err(ProbeError::from);
        owner.finish(match result {
            Ok(()) => TaskOutcome::Completed,
            Err(ProbeError::Cancelled) => TaskOutcome::Cancelled,
            Err(ProbeError::Failed(_)) => TaskOutcome::Failed,
        });
        result.map(|()| destination)
    }))
}

/// Registers a tracked batch and streams outcomes keyed by their original input line.
pub fn batch(
    center: &DownloadCenter,
    data: &DataRoot,
    options: &DownloadOptions,
    label: &str,
    links: Vec<(usize, String)>,
    report: mpsc::UnboundedSender<BatchRowResult>,
) -> Result<
    (
        TaskId,
        impl FnOnce() -> Result<BatchReport, String> + Send + use<>,
    ),
    DownloadsClosed,
> {
    let (owner, downloader) = begin(center, data, options, label, links.len())?;
    let data = data.0.clone();
    let runtime = center.runtime();
    Ok((owner.id(), move || {
        let cancellation = owner.cancellation();
        let result = run_batch(&runtime, &data, links, &downloader, cancellation, report);
        owner.finish(match &result {
            Ok(report) if report.cancelled => TaskOutcome::Cancelled,
            Ok(report) if !report.failed => TaskOutcome::Completed,
            _ => TaskOutcome::Failed,
        });
        result
    }))
}

fn begin(
    center: &DownloadCenter,
    data: &DataRoot,
    options: &DownloadOptions,
    label: &str,
    count: usize,
) -> Result<(TaskOwner, StageDownloader), DownloadsClosed> {
    let owner = center.begin(
        DownloadTaskKind::Diagnostic,
        label,
        &[StageKind::ContentFiles],
    )?;
    let stage = owner.stages().stage(StageKind::ContentFiles);
    stage.start();
    stage.set_expected(count, 0);
    let downloader = stage
        .downloader(options, &data.0)
        .with_cancellation(owner.cancellation());
    Ok((owner, downloader))
}

fn run_batch(
    runtime: &DesktopRuntime,
    data: &DataDir,
    links: Vec<(usize, String)>,
    downloader: &StageDownloader,
    cancellation: Cancellation,
    report: mpsc::UnboundedSender<BatchRowResult>,
) -> Result<BatchReport, String> {
    let directory =
        axlauncher_storage::new_download_debug_batch(data).map_err(|error| error.to_string())?;
    let _lease = downloader.hold();
    let (cancelled, failed) = runtime.block_on(transfer_batch(
        &directory,
        links,
        downloader,
        cancellation,
        report,
        DEFAULT_CONCURRENCY,
    ));
    Ok(BatchReport {
        directory,
        cancelled,
        failed,
    })
}

async fn transfer_batch(
    directory: &Path,
    links: Vec<(usize, String)>,
    downloader: &impl FileDownloader,
    cancellation: Cancellation,
    report: mpsc::UnboundedSender<BatchRowResult>,
    concurrency: usize,
) -> (bool, bool) {
    let downloads = stream::iter(links)
        .take_until(cancellation.cancelled())
        .map(|(line, url)| async move {
            let path = ManagedFile::DownloadBatchOutput(line).path(directory);
            (
                line,
                transfer(downloader, &url, &path, DownloadMode::Batch).await,
            )
        })
        .buffer_unordered(concurrency);
    let mut downloads = std::pin::pin!(downloads);
    let mut failed = false;
    let mut cancelled = false;
    while let Some((line, result)) = downloads.next().await {
        if matches!(result, Err(DownloadFailure::Cancelled)) {
            cancelled = true;
            continue;
        }
        failed |= result.is_err();
        if report
            .send((line, result.map_err(|error| error.to_string())))
            .is_err()
        {
            cancellation.cancel();
        }
    }
    (cancelled || cancellation.is_cancelled(), failed)
}

async fn transfer(
    downloader: &impl FileDownloader,
    url: &str,
    destination: &Path,
    mode: DownloadMode,
) -> Result<(), DownloadFailure> {
    downloader
        .download(
            DownloadJob {
                sources: &[url],
                destination,
                sha1: None,
                sha1_alternatives: &[],
                size: None,
                mode,
            },
            None,
        )
        .await
}

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/downloads/debug.rs"]
mod tests;
