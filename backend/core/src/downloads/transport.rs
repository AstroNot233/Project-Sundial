// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop file transfers through the shared in-process download engine.

use std::convert::Infallible;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Instant;

use axlauncher_download_engine::DownloadEngine;
use axlauncher_download_spi::{
    DownloadFailure, DownloadJob, ExtraDigest, FileDownloader, PackOrigins, TransferStats,
};
use axlauncher_network::{DnsResolution, MirrorSettings, ReqwestNetwork};
use axlauncher_observability::{Metrics, metric, redact_url};
use axlauncher_worker::Cancellation;
use tracing::Instrument;

use super::download_progress::TransferProgress;

#[path = "transport/engine_thread.rs"]
mod engine_thread;

/// Recently used route networks; each keeps its pooled connections warm.
const ROUTE_CACHE_LIMIT: usize = 8;

static ROUTES: Mutex<Vec<((Route, DnsResolution), ReqwestNetwork)>> = Mutex::new(Vec::new());

/// The origins and mirror policy one transfer may use.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::desktop) enum Route {
    Mirrors(MirrorSettings),
    Pack(PackOrigins),
}

impl Route {
    fn build(&self, dns: DnsResolution) -> Result<ReqwestNetwork, String> {
        let result = match self {
            Self::Mirrors(settings) => ReqwestNetwork::desktop_with_mirrors(settings.clone(), dns),
            Self::Pack(origins) => {
                let allows: fn(&url::Url) -> bool = match origins {
                    PackOrigins::Modrinth => |url| PackOrigins::Modrinth.allows(url, true),
                    PackOrigins::CurseForge => |url| PackOrigins::CurseForge.allows(url, true),
                    PackOrigins::None => |_| false,
                };
                let range_redirect_host =
                    (*origins == PackOrigins::CurseForge).then_some(PackOrigins::CURSEFORGE_EDGE);
                ReqwestNetwork::desktop_with_download_policy(dns, allows, range_redirect_host)
            }
        };
        result.map_err(|error| error.to_string())
    }

    /// The cached network for this route and the current name resolution.
    fn network(&self) -> Result<ReqwestNetwork, String> {
        let dns = axlauncher_worker::dns_resolution();
        let mut routes = ROUTES.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, network)) = routes
            .iter()
            .find(|((route, resolution), _)| route == self && *resolution == dns)
        {
            return Ok(network.clone());
        }
        let network = self.build(dns)?;
        if routes.len() == ROUTE_CACHE_LIMIT {
            routes.remove(0);
        }
        routes.push(((self.clone(), dns), network.clone()));
        Ok(network)
    }

    /// The job's sources plus the alternate CDNs a CurseForge file is served from.
    fn sources(&self, job: &DownloadJob<'_>) -> Vec<String> {
        let mut sources: Vec<String> = job
            .sources
            .iter()
            .map(|source| (*source).to_owned())
            .collect();
        if *self != Self::Pack(PackOrigins::CurseForge) {
            return sources;
        }
        let alternates: Vec<String> = sources
            .iter()
            .filter_map(|source| url::Url::parse(source).ok())
            .flat_map(PackOrigins::curseforge_alternates)
            .map(String::from)
            .collect();
        for url in alternates {
            let missing = !sources.contains(&url);
            sources.extend(missing.then_some(url));
        }
        sources
    }
}

/// Applies the settings' connection and bandwidth limits to every transfer.
pub(in crate::desktop) fn configure_limits(connections: NonZeroU32, speed: Option<NonZeroU64>) {
    let engine = DownloadEngine::shared();
    let connections = usize::try_from(connections.get())
        .ok()
        .and_then(NonZeroUsize::new)
        .unwrap_or(NonZeroUsize::MIN);
    engine.set_connection_limit(connections);
    engine.set_speed_limit(speed);
}

/// The engine's live transfer counters, mirrored into metrics.
pub(in crate::desktop) fn stats() -> TransferStats {
    let stats = DownloadEngine::shared().stats();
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

/// A route-bound downloader with optional stage progress and cancellation.
#[derive(Clone)]
pub(in crate::desktop) struct Downloads {
    route: Route,
    progress: Option<Arc<TransferProgress>>,
    cancel: Option<Cancellation>,
}

impl Downloads {
    pub(in crate::desktop) fn new(route: Route) -> Self {
        Self {
            route,
            progress: None,
            cancel: None,
        }
    }

    pub(in crate::desktop) fn with_progress(mut self, progress: Arc<TransferProgress>) -> Self {
        self.progress = Some(progress);
        self
    }

    /// Stops new and running transfers when `cancel` fires, before they commit.
    pub(in crate::desktop) fn with_cancellation(mut self, cancel: Cancellation) -> Self {
        self.cancel = Some(cancel);
        self
    }

    async fn transfer(
        &self,
        job: DownloadJob<'_>,
        digest: Option<ExtraDigest>,
        written: Arc<std::sync::atomic::AtomicU64>,
    ) -> Result<(), DownloadFailure> {
        let (reply, result) = tokio::sync::oneshot::channel();
        let (drained, wait) = mpsc::channel();
        let mut transfer = TransferReply { result, wait };
        engine_thread::submit(engine_thread::Request {
            route: self.route.clone(),
            job: engine_thread::OwnedJob::new(&job, self.route.sources(&job)),
            digest,
            cancel: self.cancel.clone().unwrap_or_default(),
            written,
            reply,
            drained,
        })?;
        (&mut transfer.result)
            .await
            .map_err(|_| DownloadFailure::Other("The download thread dropped a transfer.".into()))?
    }
}

struct TransferReply {
    result: tokio::sync::oneshot::Receiver<Result<(), DownloadFailure>>,
    wait: mpsc::Receiver<Infallible>,
}

impl Drop for TransferReply {
    fn drop(&mut self) {
        // The independent engine thread can drain while this caller still
        // holds its file locks, even if the async download future is dropped.
        self.result.close();
        if let Ok(never) = self.wait.recv() {
            match never {}
        }
    }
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
        let (record, written) = self
            .progress
            .as_ref()
            .map_or_else(Default::default, |progress| {
                let (record, written) = progress.begin(job.size);
                (Some(record), written)
            });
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
        let result = self.transfer(job, digest, written).instrument(span).await;
        metrics
            .histogram(metric::DOWNLOAD_DURATION)
            .observe(started.elapsed());
        if result.is_err() {
            metrics.counter(metric::DOWNLOAD_FAILURES).inc();
        }
        if let Some(record) = record {
            record.finish(result.is_ok());
        }
        result
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/core/src/downloads/transport.rs"]
mod tests;
