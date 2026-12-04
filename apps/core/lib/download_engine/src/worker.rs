use std::cell::{Cell, RefCell};
use std::num::NonZeroUsize;
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use axlauncher_download_spi::DownloadFailure;
use axlauncher_network::{DnsResolution, ReqwestNetwork};
use axlauncher_worker::downloads::{Command, Limits, Reply, Route, Transfer};
use axlauncher_worker::{Cancellation, Responder, serve};

use crate::{DownloadEngine, verify::extra_digest};

const STATS_INTERVAL: Duration = Duration::from_millis(150);
const ROUTE_CACHE_LIMIT: usize = 8;

#[allow(
    unsafe_code,
    reason = "The launcher resolves a fixed versioned C ABI export."
)]
#[unsafe(no_mangle)]
pub extern "C" fn axlauncher_downloads_v1() -> i32 {
    let downloads = Rc::new(Downloads::default());
    serve(move |command, reply, cancel| Rc::clone(&downloads).handle(command, reply, cancel))
}

#[derive(Default)]
struct Downloads {
    routes: RefCell<Vec<((Route, DnsResolution), ReqwestNetwork)>>,
    last_stats: Cell<Option<Instant>>,
    limits_revision: Cell<Option<u64>>,
}

impl Downloads {
    async fn handle(
        self: Rc<Self>,
        command: Command,
        reply: Responder<Reply>,
        cancel: Cancellation,
    ) -> Result<(), String> {
        match command {
            Command::Configure(limits) => {
                self.apply_limits(limits);
                reply.status(Reply::Stats(DownloadEngine::shared().stats()));
                Ok(())
            }
            Command::Transfer(transfer) => {
                self.apply_limits(transfer.limits());
                self.transfer(*transfer, reply, cancel).await
            }
        }
    }

    fn apply_limits(&self, limits: Limits) {
        if self
            .limits_revision
            .get()
            .is_some_and(|revision| revision >= limits.revision())
        {
            return;
        }
        let connections =
            NonZeroUsize::new(limits.connections().get() as usize).unwrap_or(NonZeroUsize::MIN);
        DownloadEngine::shared().set_connection_limit(connections);
        DownloadEngine::shared().set_speed_limit(limits.speed());
        self.limits_revision.set(Some(limits.revision()));
    }

    async fn transfer(
        self: Rc<Self>,
        transfer: Transfer,
        reply: Responder<Reply>,
        cancel: Cancellation,
    ) -> Result<(), String> {
        if !cancel.is_pending() {
            reply.send(Reply::Cancelled)?;
            return Err(DownloadFailure::Cancelled.to_string());
        }
        let network = self.network(transfer.route(), transfer.dns())?;
        let file = transfer.file();
        let sources = file.sources();
        let verify = file.digest().map(extra_digest);
        let written = Arc::default();
        let operation = DownloadEngine::shared().download_job(
            &network,
            file.job(&sources),
            verify.as_ref(),
            cancel.cancelled(),
            || cancel.begin_commit(),
            &written,
        );
        let result = self
            .run(operation, reply, &written, transfer.tracks_progress())
            .await;
        reply.status(Reply::Stats(DownloadEngine::shared().stats()));
        match &result {
            Err(DownloadFailure::NotFound(_)) => reply.send(Reply::NotFound)?,
            Err(DownloadFailure::Cancelled) => reply.send(Reply::Cancelled)?,
            _ => (),
        }
        result.map_err(|error| error.to_string())
    }

    async fn run(
        &self,
        operation: impl Future<Output = Result<(), DownloadFailure>>,
        reply: Responder<Reply>,
        written: &AtomicU64,
        track: bool,
    ) -> Result<(), DownloadFailure> {
        let mut operation = std::pin::pin!(operation);
        let mut last = 0;
        loop {
            tokio::select! {
                biased;
                result = &mut operation => {
                    if track && result.is_ok() { send_progress(reply, written, &mut last)?; }
                    return result;
                }
                () = tokio::time::sleep(STATS_INTERVAL) => {
                    self.sample(reply);
                    if track { send_progress(reply, written, &mut last)?; }
                },
            }
        }
    }

    fn sample(&self, reply: Responder<Reply>) {
        let now = Instant::now();
        if self
            .last_stats
            .get()
            .is_none_or(|last| now.duration_since(last) >= STATS_INTERVAL)
        {
            self.last_stats.set(Some(now));
            reply.status(Reply::Stats(DownloadEngine::shared().stats()));
        }
    }

    fn network(&self, route: &Route, dns: DnsResolution) -> Result<ReqwestNetwork, String> {
        let mut routes = self.routes.borrow_mut();
        if let Some((_, network)) = routes
            .iter()
            .find(|((cached, resolution), _)| cached == route && *resolution == dns)
        {
            return Ok(network.clone());
        }
        let network = route.network(dns)?;
        if routes.len() == ROUTE_CACHE_LIMIT {
            routes.remove(0);
        }
        routes.push(((route.clone(), dns), network.clone()));
        Ok(network)
    }
}

fn send_progress(
    reply: Responder<Reply>,
    written: &AtomicU64,
    last: &mut u64,
) -> Result<(), DownloadFailure> {
    let bytes = written.load(Ordering::Relaxed);
    if std::mem::replace(last, bytes) != bytes {
        reply
            .send(Reply::Progress(bytes))
            .map_err(DownloadFailure::Other)?;
    }
    Ok(())
}
