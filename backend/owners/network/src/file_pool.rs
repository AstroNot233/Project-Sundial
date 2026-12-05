// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Independent connection pools that spread multiplexed file transfers.
//!
//! One HTTP/2 connection caps throughput at its flow-control window per round
//! trip and stalls every stream when it loses a packet. Each shard owns its own
//! pool, so a burst of requests to one origin uses several connections.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axlauncher_network_spi::FetchError;
use reqwest::{Client, ClientBuilder};
use url::Url;

/// Connection pools per multiplexed file client.
const SHARDS: usize = 8;
/// Large enough for about 100 MiB/s per connection at a 150 ms round trip.
const CONNECTION_WINDOW: u32 = 16 * 1024 * 1024;
const STREAM_WINDOW: u32 = 4 * 1024 * 1024;
/// A silent connection fails within seconds instead of holding its streams.
const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(10);
const KEEP_ALIVE_TIMEOUT: Duration = Duration::from_secs(5);

/// Clients for file transfers whose protocol may multiplex requests.
#[derive(Debug, Clone)]
pub(super) struct FilePool {
    shards: Arc<[Shard]>,
    next: Arc<AtomicUsize>,
}

#[derive(Debug)]
struct Shard {
    client: Client,
    origins: Mutex<HashMap<String, Arc<Warmup>>>,
}

/// Lets one request per origin establish a shard's connection before the rest.
///
/// Without it, a cold burst opens one TLS connection per request because the
/// pool only learns the negotiated protocol after the first handshake.
#[derive(Debug, Default)]
struct Warmup {
    ready: AtomicBool,
    first: tokio::sync::Mutex<()>,
}

impl FilePool {
    pub(super) fn build(builder: impl Fn() -> ClientBuilder) -> Result<Self, FetchError> {
        let shards = (0..SHARDS)
            .map(|_| {
                tuned(builder())
                    .build()
                    .map(Shard::new)
                    .map_err(|error| FetchError::Fatal(error.to_string()))
            })
            .collect::<Result<Arc<[_]>, _>>()?;
        Ok(Self::from_shards(shards))
    }

    /// A pool that sends every request through one caller-supplied client.
    pub(super) fn single(client: Client) -> Self {
        Self::from_shards(Arc::new([Shard::new(client)]))
    }

    fn from_shards(shards: Arc<[Shard]>) -> Self {
        Self {
            shards,
            next: Arc::default(),
        }
    }

    /// Sends a request on the next shard after its origin has a live connection.
    pub(super) async fn send<T, E>(
        &self,
        url: &str,
        send: impl AsyncFnOnce(&Client) -> Result<T, E>,
    ) -> Result<T, E> {
        // Both constructors supply at least one shard, so the index is in bounds.
        let index = self.next.fetch_add(1, Ordering::Relaxed) % self.shards.len();
        self.shards[index].send(url, send).await
    }
}

impl Shard {
    fn new(client: Client) -> Self {
        Self {
            client,
            origins: Mutex::default(),
        }
    }

    async fn send<T, E>(
        &self,
        url: &str,
        send: impl AsyncFnOnce(&Client) -> Result<T, E>,
    ) -> Result<T, E> {
        let request = send(&self.client);
        match self.warmup(url) {
            Some(warmup) => warmup.admit(request).await,
            None => request.await,
        }
    }

    fn warmup(&self, url: &str) -> Option<Arc<Warmup>> {
        let url = Url::parse(url).ok()?;
        let origin = url.origin().ascii_serialization();
        let mut origins = self
            .origins
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Some(Arc::clone(origins.entry(origin).or_default()))
    }
}

impl Warmup {
    async fn admit<T, E>(&self, request: impl Future<Output = Result<T, E>>) -> Result<T, E> {
        if self.ready.load(Ordering::Acquire) {
            return request.await;
        }
        let first = self.first.lock().await;
        if self.ready.load(Ordering::Acquire) {
            drop(first);
            return request.await;
        }
        let result = request.await;
        if result.is_ok() {
            self.ready.store(true, Ordering::Release);
        }
        drop(first);
        result
    }
}

fn tuned(builder: ClientBuilder) -> ClientBuilder {
    builder
        .http2_initial_connection_window_size(CONNECTION_WINDOW)
        .http2_initial_stream_window_size(STREAM_WINDOW)
        .http2_keep_alive_interval(KEEP_ALIVE_INTERVAL)
        .http2_keep_alive_timeout(KEEP_ALIVE_TIMEOUT)
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/network/src/file_pool.rs"]
mod tests;
