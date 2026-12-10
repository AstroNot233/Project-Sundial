// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The thread that runs every desktop file transfer.
//!
//! Engine transfer futures borrow network bodies that are not `Send`, so they
//! run concurrently on one single-threaded executor. Callers on any thread
//! hand it an owned request and await a `Send` reply; the route networks and
//! their pooled connections stay on this thread for the process lifetime.

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, OnceLock, mpsc as sync_mpsc};

use axlauncher_download_engine::DownloadEngine;
use axlauncher_download_spi::{DownloadFailure, DownloadJob, DownloadMode, ExtraDigest};
use axlauncher_worker::Cancellation;
use tokio::sync::{mpsc, oneshot};

use super::Route;

static SENDER: OnceLock<Result<mpsc::UnboundedSender<Request>, String>> = OnceLock::new();

/// One transfer with everything it needs, independent of the caller's borrows.
pub(super) struct Request {
    pub(super) route: Route,
    pub(super) job: OwnedJob,
    pub(super) digest: Option<ExtraDigest>,
    pub(super) cancel: Cancellation,
    pub(super) written: Arc<AtomicU64>,
    pub(super) reply: oneshot::Sender<Result<(), DownloadFailure>>,
    pub(super) drained: sync_mpsc::Sender<Infallible>,
}

pub(super) struct OwnedJob {
    pub(super) sources: Vec<String>,
    pub(super) destination: PathBuf,
    pub(super) sha1: Option<String>,
    pub(super) sha1_alternatives: Vec<String>,
    pub(super) size: Option<u64>,
    pub(super) mode: DownloadMode,
}

impl OwnedJob {
    pub(super) fn new(job: &DownloadJob<'_>, sources: Vec<String>) -> Self {
        Self {
            sources,
            destination: job.destination.to_owned(),
            sha1: job.sha1.map(str::to_owned),
            sha1_alternatives: job.sha1_alternatives.to_vec(),
            size: job.size,
            mode: job.mode,
        }
    }
}

/// Queues `request` on the transfer thread, starting it on first use.
pub(super) fn submit(request: Request) -> Result<(), DownloadFailure> {
    let sender = SENDER
        .get_or_init(start)
        .as_ref()
        .map_err(|error| DownloadFailure::Other(error.clone()))?;
    sender
        .send(request)
        .map_err(|_| DownloadFailure::Other("The download thread has stopped.".into()))
}

fn start() -> Result<mpsc::UnboundedSender<Request>, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("Could not start the download runtime: {error}"))?;
    let (sender, receiver) = mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("axlauncher-downloads".into())
        .spawn(move || serve(&runtime, receiver))
        .map_err(|error| format!("Could not start the download thread: {error}"))?;
    Ok(sender)
}

fn serve(runtime: &tokio::runtime::Runtime, mut requests: mpsc::UnboundedReceiver<Request>) {
    let local = tokio::task::LocalSet::new();
    local.block_on(runtime, async move {
        while let Some(request) = requests.recv().await {
            drop(tokio::task::spawn_local(run(request)));
        }
    });
}

/// Runs one transfer until it settles, its caller cancels or the caller leaves.
async fn run(request: Request) {
    let Request {
        route,
        job,
        digest,
        cancel,
        written,
        mut reply,
        drained: _drained,
    } = request;
    let result = async {
        let network = route.network()?;
        let sources: Vec<&str> = job.sources.iter().map(String::as_str).collect();
        let job = DownloadJob {
            sources: &sources,
            destination: &job.destination,
            sha1: job.sha1.as_deref(),
            sha1_alternatives: &job.sha1_alternatives,
            size: job.size,
            mode: job.mode,
        };
        let cancelled = async {
            tokio::select! {
                () = cancel.cancelled() => (),
                () = reply.closed() => (),
            }
        };
        // The engine commits this file once it passes the gate. The task owns
        // the separate transition that makes its final publication irreversible.
        DownloadEngine::shared()
            .download_cancellable(
                &network,
                job,
                digest,
                cancelled,
                || !cancel.is_cancelled(),
                &written,
            )
            .await
    }
    .await;
    if reply.send(result).is_err() {
        tracing::debug!("a download finished after its caller left");
    }
}
