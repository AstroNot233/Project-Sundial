// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;
use std::fs;
use std::num::NonZeroUsize;
use std::path::Path;
use std::time::Duration;

use axlauncher_download_spi::{DownloadJob, DownloadMode};
use axlauncher_network_spi::{
    ByteRange, DownloadBody, DownloadMirror, DownloadProtocol, DownloadResponse, FetchError,
    Network, RangeRequest, ResponseRange,
};
use bytes::Bytes;

use super::range_identity::representation;
use super::retry_tests::{OLD_TAG, PRIMARY, job, paused};
use super::{DownloadEngine, DownloadPolicy, test_tempfile};

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;
const MIRROR: &str = "https://mirror.invalid/file";

/// Serves deterministic objects in paced chunks and records each request.
struct ObjectNetwork {
    total: u64,
    others: Vec<(String, u64)>,
    mirror: bool,
    requests: RefCell<Vec<(String, Option<ByteRange>)>>,
}

impl ObjectNetwork {
    fn new(total: u64, mirror: bool) -> Self {
        Self {
            total,
            others: Vec::new(),
            mirror,
            requests: RefCell::default(),
        }
    }

    /// The size of the object at `url`; the primary and mirror serve `total`.
    fn size(&self, url: &str) -> u64 {
        self.others
            .iter()
            .find(|(other, _)| other == url)
            .map_or(self.total, |(_, size)| *size)
    }

    fn requests_to(&self, url: &str) -> usize {
        self.requests
            .borrow()
            .iter()
            .filter(|(requested, _)| requested == url)
            .count()
    }

    fn ranges(&self) -> Vec<Option<ByteRange>> {
        self.requests
            .borrow()
            .iter()
            .map(|(_, range)| *range)
            .collect()
    }
}

impl Network for ObjectNetwork {
    async fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
        panic!("assets use file transfers")
    }

    fn download_mirror(&self, _: &str, _: bool) -> Option<DownloadMirror> {
        self.mirror.then(|| DownloadMirror {
            url: MIRROR.into(),
            preferred: true,
        })
    }

    async fn open_download(
        &self,
        url: &str,
        _: DownloadProtocol,
        range: Option<RangeRequest<'_>>,
    ) -> Result<DownloadResponse<impl DownloadBody>, FetchError> {
        let interval = range.map(|request| request.interval);
        let total = self.size(url);
        self.requests.borrow_mut().push((url.to_owned(), interval));
        Ok(DownloadResponse {
            range: interval.map(|interval| ResponseRange { interval, total }),
            length: None,
            representation: Some(representation(url, Some(OLD_TAG))),
            body: PacedBody {
                remaining: interval.unwrap_or(ByteRange {
                    start: 0,
                    end: total,
                }),
            },
        })
    }
}

struct PacedBody {
    remaining: ByteRange,
}

impl DownloadBody for PacedBody {
    async fn next_chunk(&mut self) -> Result<Option<Bytes>, FetchError> {
        let ByteRange { start, end } = self.remaining;
        if start == end {
            return Ok(None);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        let next = end.min(start + 64 * KIB);
        self.remaining.start = next;
        Ok(Some(pattern(start, next).into()))
    }
}

fn pattern(start: u64, end: u64) -> Vec<u8> {
    (start..end).map(|offset| (offset % 251) as u8).collect()
}

fn engine(connections: usize) -> DownloadEngine {
    let connections = NonZeroUsize::new(connections).unwrap();
    DownloadEngine::new(DownloadPolicy {
        connections,
        connections_per_file: connections,
        ..DownloadPolicy::default()
    })
}

fn streamed_asset(path: &Path, size: u64) -> DownloadJob<'_> {
    DownloadJob {
        mode: DownloadMode::MinecraftAsset,
        ..job(path, &[PRIMARY], size)
    }
}

#[test]
fn an_asset_above_the_buffer_starts_with_one_range_over_the_object() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let path = root.path().join("asset");
        let network = ObjectNetwork::new(65537, false);

        engine(4)
            .download(&network, streamed_asset(&path, network.total))
            .await
            .unwrap();

        assert_eq!(
            network.ranges(),
            [Some(ByteRange {
                start: 0,
                end: 65537
            })]
        );
        assert_eq!(fs::read(&path).unwrap(), pattern(0, network.total));
    });
}

#[test]
fn the_last_large_asset_splits_across_free_connections() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let path = root.path().join("asset");
        let network = ObjectNetwork::new(8 * MIB, false);

        engine(4)
            .download(&network, streamed_asset(&path, network.total))
            .await
            .unwrap();

        let ranges = network.ranges();
        assert_eq!(
            ranges[0],
            Some(ByteRange {
                start: 0,
                end: 8 * MIB
            })
        );
        let mut starts: Vec<_> = ranges.iter().flatten().map(|range| range.start).collect();
        starts.sort_unstable();
        assert_eq!(starts, [0, 2 * MIB, 4 * MIB, 6 * MIB]);
        assert_eq!(fs::read(&path).unwrap(), pattern(0, network.total));
    });
}

#[test]
fn assets_from_a_mirror_keep_one_whole_object_request() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let path = root.path().join("asset");
        let network = ObjectNetwork::new(8 * MIB, true);

        engine(4)
            .download(&network, streamed_asset(&path, network.total))
            .await
            .unwrap();

        assert_eq!(*network.requests.borrow(), [(MIRROR.to_owned(), None)]);
        assert_eq!(fs::read(&path).unwrap(), pattern(0, network.total));
    });
}

#[test]
fn a_large_asset_takes_free_connections_once_its_peers_finish() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let mut network = ObjectNetwork::new(8 * MIB, false);
        let peers: Vec<_> = (0..3)
            .map(|index| format!("https://primary.invalid/peer{index}"))
            .collect();
        network.others = peers.iter().map(|url| (url.clone(), MIB)).collect();
        let engine = engine(4);
        let large = root.path().join("large");
        let peer_paths: Vec<_> = (0..3)
            .map(|index| root.path().join(index.to_string()))
            .collect();
        let peer_sources: Vec<[&str; 1]> = peers.iter().map(|url| [url.as_str()]).collect();

        let peer_jobs = peer_paths.iter().zip(&peer_sources).map(|(path, sources)| {
            engine.download(
                &network,
                DownloadJob {
                    mode: DownloadMode::MinecraftAsset,
                    ..job(path, sources, MIB)
                },
            )
        });
        let large_job = engine.download(&network, streamed_asset(&large, network.total));
        let (large_result, peer_results) =
            futures::join!(large_job, futures::future::join_all(peer_jobs));

        large_result.unwrap();
        assert!(peer_results.iter().all(Result::is_ok));
        for peer in &peers {
            assert_eq!(
                network.requests_to(peer),
                1,
                "{peer} shared the connections"
            );
        }
        assert!(network.requests_to(PRIMARY) > 1);
        assert_eq!(fs::read(&large).unwrap(), pattern(0, network.total));
    });
}
