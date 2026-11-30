use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use axlauncher_download_spi::DownloadFailure;
use axlauncher_network::ReqwestNetwork;
use axlauncher_worker::downloads::{Reply, Transfer, TransferRoute};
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
    serve(move |transfer, reply, cancel| Rc::clone(&downloads).transfer(transfer, reply, cancel))
}

#[derive(Default)]
struct Downloads {
    routes: RefCell<Vec<(TransferRoute, ReqwestNetwork)>>,
    last_stats: Cell<Option<Instant>>,
}

impl Downloads {
    async fn transfer(
        self: Rc<Self>,
        transfer: Transfer,
        reply: Responder<Reply>,
        cancel: Cancellation,
    ) -> Result<(), String> {
        if !cancel.is_pending() {
            return Err("Download cancelled.".into());
        }
        let network = self.network(transfer.route())?;
        let file = transfer.file();
        let sources = file.sources();
        let verify = file.digest().map(extra_digest);
        let operation = DownloadEngine::shared().download_job(
            &network,
            file.job(&sources),
            verify.as_ref(),
            cancel.cancelled(),
            || cancel.begin_commit(),
        );
        let result = self.run(operation, reply).await;
        reply.status(Reply::Stats(DownloadEngine::shared().stats()));
        if matches!(&result, Err(DownloadFailure::NotFound(_))) {
            reply.send(Reply::NotFound)?;
        }
        result.map_err(|error| error.to_string())
    }

    async fn run(
        &self,
        operation: impl Future<Output = Result<(), DownloadFailure>>,
        reply: Responder<Reply>,
    ) -> Result<(), DownloadFailure> {
        let mut operation = std::pin::pin!(operation);
        loop {
            tokio::select! {
                biased;
                result = &mut operation => return result,
                () = tokio::time::sleep(STATS_INTERVAL) => self.sample(reply),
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

    fn network(&self, route: &TransferRoute) -> Result<ReqwestNetwork, String> {
        let mut routes = self.routes.borrow_mut();
        if let Some((_, network)) = routes.iter().find(|(cached, _)| cached == route) {
            return Ok(network.clone());
        }
        let network = route.network()?;
        if routes.len() == ROUTE_CACHE_LIMIT {
            routes.remove(0);
        }
        routes.push((route.clone(), network.clone()));
        Ok(network)
    }
}
