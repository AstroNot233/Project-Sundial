//! Desktop-side routing and diagnostics for embedded file transfers.

use std::num::{NonZeroU32, NonZeroU64};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::Instant;

use axlauncher_download_spi::{
    DownloadFailure, DownloadJob, DownloadOutcome, ExtraDigest, FileDownloader, MissingFile,
    TransferStats, batch,
};
use axlauncher_observability::{Metrics, metric, redact_url};
use axlauncher_storage::DataDir;
use futures::Stream;
use tracing::Instrument;

use crate::{Cancellation, Event, Image, Lease, Request, Service, WorkerKind};

use crate::download_progress::Record;
use crate::downloads::{Command, File, Limits, Reply, Route, Transfer, TransferProgress};

static LIMITS: LazyLock<Mutex<Limits>> = LazyLock::new(Mutex::default);
static WORKER: OnceLock<Service<Reply>> = OnceLock::new();

pub fn configure_limits(connections: NonZeroU32, speed: Option<NonZeroU64>) {
    let mut limits = LIMITS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if limits.connections() == connections && limits.speed() == speed {
        return;
    }
    *limits = Limits::new(limits.revision().saturating_add(1), connections, speed);
    if let Some(worker) = WORKER.get() {
        worker.notify_if_running(Command::Configure(*limits));
    }
}

fn transfer_command(transfer: Transfer) -> Command {
    let limits = *LIMITS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Command::Transfer(Box::new(transfer.with_limits(limits)))
}

pub(crate) fn configure(image: Image, executable: Result<PathBuf, String>) {
    let _ = WORKER.set(Service::new(WorkerKind::Downloads, image, executable));
}

pub(crate) fn close() {
    if let Some(worker) = WORKER.get() {
        worker.close();
    }
}

pub(crate) fn wait_closed() {
    if let Some(worker) = WORKER.get() {
        worker.wait_until_reaped();
    }
}

/// Reads cached worker telemetry without starting or keeping it alive.
pub fn stats() -> TransferStats {
    let stats = match WORKER.get().and_then(Service::status) {
        Some((true, Reply::Stats(stats))) => stats,
        Some((false, Reply::Stats(mut stats))) => {
            stats.active_connections = 0;
            stats
        }
        _ => TransferStats::default(),
    };
    let metrics = Metrics::global();
    metrics
        .gauge(metric::DOWNLOAD_ACTIVE_CONNECTIONS)
        .set(stats.active_connections as i64);
    metrics
        .gauge(metric::DOWNLOAD_CONNECTION_LIMIT)
        .set(stats.connection_limit as i64);
    metrics
        .gauge(metric::DOWNLOAD_BYTES_RECEIVED)
        .set(stats.bytes_received as i64);
    stats
}

#[derive(Clone)]
pub struct Downloads {
    data: DataDir,
    route: Route,
    progress: Option<Arc<TransferProgress>>,
    cancel: Option<Cancellation>,
}

impl Downloads {
    pub fn new(data: DataDir, route: Route) -> Self {
        Self {
            data,
            route,
            progress: None,
            cancel: None,
        }
    }

    pub fn with_progress(mut self, progress: Arc<TransferProgress>) -> Self {
        self.progress = Some(progress);
        self
    }

    /// Requests cancellation while retaining ownership until the worker settles the transfer.
    pub fn with_cancellation(mut self, cancel: Cancellation) -> Self {
        self.cancel = Some(cancel);
        self
    }

    /// Keeps the shared process available across a multi-file operation without starting it.
    pub fn hold(&self) -> DownloadLease {
        DownloadLease {
            _lease: WORKER.get().map(Service::hold),
        }
    }

    pub(crate) fn start_guarded(
        &self,
        file: File,
        writer_lock: Arc<[std::fs::File]>,
    ) -> Result<(Request<Reply>, Option<Record>), String> {
        let mut progress = self
            .progress
            .as_ref()
            .map(|progress| progress.begin(file.size()));
        let result = self.request_guarded(file, writer_lock);
        if result.is_err()
            && let Some(progress) = progress.take()
        {
            progress.finish(false);
        }
        result.map(|request| (request, progress))
    }

    fn request_guarded(
        &self,
        file: File,
        writer_lock: Arc<[std::fs::File]>,
    ) -> Result<Request<Reply>, String> {
        Metrics::global().counter(metric::DOWNLOAD_FILES).inc();
        let worker = WORKER
            .get()
            .ok_or("The embedded download worker is unavailable.")?;
        worker.request_guarded(
            &self.data,
            transfer_command(
                Transfer::with_file(self.route.clone(), file)
                    .with_progress(self.progress.is_some()),
            ),
            Some(writer_lock),
        )
    }

    /// Drain a relayed write to the genuine terminal reply or confirmed process exit.
    pub(crate) async fn finish_guarded(
        request: Request<Reply>,
        cancel: Cancellation,
        mut progress: Option<Record>,
    ) -> Result<(), DownloadFailure> {
        let result = drain_transfer(request, Some(cancel), progress.as_mut()).await;
        if let Some(progress) = progress {
            progress.finish(result.is_ok());
        }
        result
    }
}

async fn drain_transfer(
    mut request: Request<Reply>,
    mut cancel: Option<Cancellation>,
    mut progress: Option<&mut Record>,
) -> Result<(), DownloadFailure> {
    let mut terminal = None;
    let mut invalid = false;
    let mut reply = next_reply(&mut request, &mut cancel).await;
    while let Some(Event::Reply(frame)) = reply {
        match frame {
            Reply::Progress(bytes) if terminal.is_none() => {
                update_progress(progress.as_deref_mut(), bytes)
            }
            Reply::NotFound | Reply::Cancelled if terminal.is_none() => terminal = Some(frame),
            _ => {
                invalid = true;
                request.cancel();
            }
        }
        reply = next_reply(&mut request, &mut cancel).await;
    }
    if let Some(Event::Finished(result)) = reply {
        if invalid || (terminal.is_some() && result.is_ok()) {
            return Err("The download worker sent an invalid reply.".into());
        }
        return result.map_err(|message| match terminal {
            Some(Reply::Cancelled) => DownloadFailure::Cancelled,
            Some(Reply::NotFound) => DownloadFailure::NotFound(message),
            _ => DownloadFailure::Other(message),
        });
    }
    request.wait_for_process().await;
    Err("The download worker exited without a terminal reply.".into())
}

async fn next_reply(
    request: &mut Request<Reply>,
    cancel: &mut Option<Cancellation>,
) -> Option<Event<Reply>> {
    let Some(signal) = cancel.as_ref() else {
        return request.next().await;
    };
    tokio::select! {
        biased;
        () = signal.cancelled() => {
            *cancel = None;
            request.cancel();
            request.next().await
        }
        reply = request.next() => reply,
    }
}

fn update_progress(progress: Option<&mut Record>, bytes: u64) {
    if let Some(progress) = progress {
        progress.update(bytes);
    }
}

pub struct DownloadLease {
    _lease: Option<Lease<'static, Reply>>,
}

impl FileDownloader for Downloads {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        digest: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        if self.cancel.as_ref().is_some_and(Cancellation::is_cancelled) {
            return Err(DownloadFailure::Cancelled);
        }
        let mut progress = self
            .progress
            .as_ref()
            .map(|progress| progress.begin(job.size));
        let started = Instant::now();
        let metrics = Metrics::global();
        metrics.counter(metric::DOWNLOAD_FILES).inc();
        if let Some(size) = job.size {
            metrics.counter(metric::DOWNLOAD_BYTES).add(size);
        }
        let host = job
            .sources
            .first()
            .map_or_else(|| "<unknown>".to_owned(), |url| redact_url(url).to_string());
        let span = tracing::info_span!("download.file", host = %host);
        let result = async {
            let worker = WORKER
                .get()
                .ok_or("The embedded download worker is unavailable.")?;
            let transfer = Transfer::new(self.route.clone(), job, digest)
                .map_err(|error| error.to_string())?
                .with_progress(progress.is_some());
            let response = worker.request(&self.data, transfer_command(transfer))?;
            drain_transfer(response, self.cancel.clone(), progress.as_mut()).await
        }
        .instrument(span)
        .await;
        metrics
            .histogram(metric::DOWNLOAD_DURATION)
            .observe(started.elapsed());
        if result.is_err() {
            metrics.counter(metric::DOWNLOAD_FAILURES).inc();
        }
        if let Some(progress) = progress {
            progress.finish(result.is_ok());
        }
        result
    }

    fn batch<'a>(
        &'a self,
        files: &'a [MissingFile],
        concurrency: usize,
    ) -> impl Stream<Item = DownloadOutcome> + 'a {
        let hold = self.hold();
        use futures::StreamExt;
        batch(self, files, concurrency).map(move |outcome| {
            let _ = &hold;
            outcome
        })
    }
}
