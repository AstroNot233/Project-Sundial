// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::Cell;
use std::num::NonZeroUsize;
use std::path::Path;

use axlauncher_download_spi::{DEFAULT_CONCURRENCY, DownloadMode};
use axlauncher_network_spi::{DownloadBody, DownloadResponse, FetchError, RangeRequest};
use bytes::Bytes;
use futures::{StreamExt, stream};
use tokio::sync::{Semaphore, oneshot};

use super::{
    DownloadEngine, DownloadJob, DownloadPolicy, DownloadProtocol, Network, test_tempfile,
};
use crate::retry_tests::{PRIMARY, Script, job, paused, poll_until, whole};

struct AssetNetwork {
    body: Bytes,
    started: Cell<usize>,
    release: Semaphore,
}

impl AssetNetwork {
    fn new(body: Bytes) -> Self {
        Self {
            body,
            started: Cell::new(0),
            release: Semaphore::new(0),
        }
    }
}

impl Network for AssetNetwork {
    async fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
        panic!("assets use file transfers")
    }

    async fn open_download(
        &self,
        _: &str,
        protocol: DownloadProtocol,
        range: Option<RangeRequest<'_>>,
    ) -> Result<DownloadResponse<impl DownloadBody>, FetchError> {
        assert_eq!(protocol, DownloadProtocol::Automatic);
        assert!(range.is_none());
        self.started.set(self.started.get() + 1);
        // Closing the gate releases both current and future requests.
        assert!(self.release.acquire().await.is_err());
        Ok(whole(self.body.clone(), false))
    }
}

fn asset<'a>(path: &'a Path, size: u64, sha1: &'a str) -> DownloadJob<'a> {
    DownloadJob {
        mode: DownloadMode::MinecraftAsset,
        sha1: Some(sha1),
        ..job(path, &[PRIMARY], size)
    }
}

#[test]
fn a_buffered_asset_uses_one_whole_object_request() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let path = root.path().join("asset");
        let bytes = Bytes::from(vec![0; 65536]);
        let network = AssetNetwork::new(bytes.clone());
        network.release.close();
        DownloadEngine::default()
            .download(
                &network,
                asset(&path, 65536, "1adc95bebe9eea8c112d40cd04ab7a8d75c4f961"),
            )
            .await
            .unwrap();
        assert_eq!(network.started.get(), 1);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    });
}

#[test]
fn asset_requests_respect_the_asset_global_and_host_caps() {
    paused(check_concurrency(
        300,
        NonZeroUsize::MAX,
        DEFAULT_CONCURRENCY,
    ));
    paused(check_concurrency(8, NonZeroUsize::MAX, 8));
    paused(check_concurrency(256, NonZeroUsize::new(16).unwrap(), 16));
}

async fn check_concurrency(global: usize, host: NonZeroUsize, expected: usize) {
    let root = test_tempfile::tempdir().unwrap();
    let engine = DownloadEngine::new(DownloadPolicy {
        connections: NonZeroUsize::new(global).unwrap(),
        connections_per_host: host,
        ..DownloadPolicy::default()
    });
    let network = AssetNetwork::new(Bytes::from_static(b"abc"));
    let count = expected + 8;
    let jobs =
        stream::iter(0..count).map(|index| download_fixture(&engine, &network, root.path(), index));
    let mut run = Box::pin(jobs.buffer_unordered(count).collect::<Vec<_>>());
    poll_until(&mut run, || network.started.get() == expected).await;
    assert_eq!(engine.stats().active_connections, expected);
    network.release.close();
    assert!(run.await.iter().all(Result::is_ok));
    assert_eq!(network.started.get(), count);
}

async fn download_fixture(
    engine: &DownloadEngine,
    network: &AssetNetwork,
    root: &Path,
    index: usize,
) -> Result<(), String> {
    let path = root.join(index.to_string());
    engine
        .download(
            network,
            asset(&path, 3, "a9993e364706816aba3e25717850c26c9cd0d89d"),
        )
        .await
}

#[test]
fn buffered_asset_retries_bad_content_and_never_commits_it() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let path = root.path().join("asset");
        std::fs::write(&path, b"old").unwrap();
        let requests = Cell::new(0);
        let network = Script(|_: &str, _: Option<RangeRequest<'_>>| {
            requests.set(requests.get() + 1);
            // Exercise the streaming length check without a Content-Length.
            let bytes: &[u8] = match requests.get() {
                1 => b"oversize",
                _ => b"bad",
            };
            let mut response = whole(bytes, false);
            response.length = None;
            Ok(response)
        });
        let error = DownloadEngine::default()
            .download(
                &network,
                asset(&path, 3, "a9993e364706816aba3e25717850c26c9cd0d89d"),
            )
            .await
            .unwrap_err();
        assert!(error.contains("SHA-1 mismatch"), "{error}");
        assert_eq!(requests.get(), 2);
        assert_eq!(std::fs::read(path).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    });
}

#[test]
fn cancelling_an_asset_releases_its_request_without_replacing_the_file() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let path = root.path().join("asset");
        std::fs::write(&path, b"old").unwrap();
        let engine = DownloadEngine::default();
        let network = AssetNetwork::new(Bytes::from_static(b"abc"));
        let (cancel, cancelled) = oneshot::channel();
        let written = std::sync::Arc::default();
        let request = asset(&path, 3, "a9993e364706816aba3e25717850c26c9cd0d89d");
        let mut download = Box::pin(engine.download_job(
            &network,
            request,
            None,
            async {
                cancelled.await.unwrap();
            },
            || panic!("cancelled asset must not commit"),
            &written,
        ));
        poll_until(&mut download, || network.started.get() == 1).await;
        cancel.send(()).unwrap();
        assert_eq!(
            download.await.unwrap_err().to_string(),
            "Download cancelled."
        );
        assert_eq!(engine.stats().active_connections, 0);
        assert_eq!(std::fs::read(path).unwrap(), b"old");
    });
}

const ABC_SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

/// Holds the first `stalls` responses for `delay` and answers the rest at once.
struct StallingNetwork {
    stalls: usize,
    delay: std::time::Duration,
    started: Cell<usize>,
}

impl StallingNetwork {
    fn new(stalls: usize, delay: std::time::Duration) -> Self {
        Self {
            stalls,
            delay,
            started: Cell::new(0),
        }
    }
}

impl Network for StallingNetwork {
    async fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
        panic!("assets use file transfers")
    }

    async fn open_download(
        &self,
        _: &str,
        _: DownloadProtocol,
        _: Option<RangeRequest<'_>>,
    ) -> Result<DownloadResponse<impl DownloadBody>, FetchError> {
        let index = self.started.get();
        self.started.set(index + 1);
        if index < self.stalls {
            tokio::time::sleep(self.delay).await;
        }
        Ok(whole(Bytes::from_static(b"abc"), false))
    }
}

const HOUR: std::time::Duration = std::time::Duration::from_secs(3600);

#[test]
fn a_stalled_asset_request_is_hedged_and_the_backup_wins() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let path = root.path().join("asset");
        let network = StallingNetwork::new(1, HOUR);
        let started = tokio::time::Instant::now();

        DownloadEngine::default()
            .download(&network, asset(&path, 3, ABC_SHA1))
            .await
            .unwrap();

        assert_eq!(network.started.get(), 2);
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
    });
}

#[test]
fn a_stalled_asset_retries_when_only_one_buffer_is_available() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let path = root.path().join("asset");
        let network = StallingNetwork::new(1, HOUR);
        let engine = DownloadEngine::new(DownloadPolicy {
            buffer_bytes: NonZeroUsize::new(crate::resources::BUFFER_BYTES).unwrap(),
            ..DownloadPolicy::default()
        });
        tokio::time::timeout(
            std::time::Duration::from_secs(12),
            engine.download(&network, asset(&path, 3, ABC_SHA1)),
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(network.started.get(), 2);
        assert_eq!(engine.stats().active_connections, 0);
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
    });
}

#[test]
fn stalled_asset_attempts_time_out_and_the_source_retries() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let path = root.path().join("asset");
        let network = StallingNetwork::new(2, HOUR);
        let started = tokio::time::Instant::now();

        DownloadEngine::default()
            .download(&network, asset(&path, 3, ABC_SHA1))
            .await
            .unwrap();

        assert_eq!(network.started.get(), 3);
        assert!(started.elapsed() < std::time::Duration::from_secs(15));
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
    });
}

#[test]
fn a_speed_cap_waits_for_a_slow_asset_without_duplicates() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let path = root.path().join("asset");
        let slow = std::time::Duration::from_secs(20);
        let network = StallingNetwork::new(1, slow);
        let engine = DownloadEngine::new(DownloadPolicy {
            bytes_per_second: std::num::NonZeroU64::new(1 << 30),
            ..DownloadPolicy::default()
        });
        let started = tokio::time::Instant::now();

        engine
            .download(&network, asset(&path, 3, ABC_SHA1))
            .await
            .unwrap();

        assert_eq!(network.started.get(), 1);
        assert!(started.elapsed() >= slow);
    });
}
