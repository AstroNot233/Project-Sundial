// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;
use std::fs;
use std::future::pending;
use std::num::NonZeroUsize;
use std::time::Duration;

use axlauncher_network_spi::{
    ByteRange, DownloadBody, DownloadProtocol, DownloadResponse, FetchError, Network, RangeRequest,
    ResponseRange,
};
use bytes::Bytes;
use futures::FutureExt;

use super::range_identity::representation;
use super::retry_tests::{ALTERNATE, OLD_TAG, PRIMARY, job, paused, poll_until};
use super::{DownloadEngine, DownloadPolicy, test_tempfile};

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

#[test]
fn contention_keeps_one_request_per_file() {
    paused(check_contention(false));
}

#[test]
fn a_share_increase_splits_a_running_request() {
    paused(check_contention(true));
}

async fn check_contention(release: bool) {
    let root = test_tempfile::tempdir().unwrap();
    let hog_path = root.path().join("hog");
    let destination = root.path().join("file");
    let network = PacedNetwork::new(2 * MIB);
    let engine = engine(DownloadProtocol::Http1, 2);
    let mut hog = engine
        .download(&network, job(&hog_path, &[ALTERNATE], 2))
        .boxed_local();
    poll_until(&mut hog, || engine.stats().active_connections == 1).await;
    let mut file = engine
        .download(&network, job(&destination, &[PRIMARY], network.total))
        .boxed_local();
    poll_until(&mut file, || !network.requests.borrow().is_empty()).await;
    let mut hog = Some(hog);
    if release {
        drop(hog.take());
    }
    file.await.unwrap();
    let mut expected = vec![ByteRange {
        start: 0,
        end: 2 * MIB,
    }];
    if release {
        expected.push(ByteRange {
            start: MIB,
            end: 2 * MIB,
        });
    }
    assert_eq!(*network.requests.borrow(), expected);
    assert_eq!(fs::read(destination).unwrap(), pattern(0, network.total));
}

#[test]
fn a_slow_segments_tail_is_reassigned_after_a_peer_finishes() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let destination = root.path().join("file");
        let network = PacedNetwork::new(8 * MIB);
        engine(DownloadProtocol::Http1, 3)
            .download(&network, job(&destination, &[PRIMARY], network.total))
            .await
            .unwrap();
        let calls = network.requests.into_inner();
        assert_eq!(
            calls[0],
            ByteRange {
                start: 0,
                end: 8 * MIB
            }
        );
        assert_eq!(
            calls[1],
            ByteRange {
                start: 4 * MIB,
                end: 8 * MIB
            }
        );
        assert_eq!(
            calls[2],
            ByteRange {
                start: 2 * MIB,
                end: 4 * MIB
            }
        );
        // The first connection has written 192 KiB and keeps the minimum 512 KiB.
        assert_eq!(
            calls[3],
            ByteRange {
                start: 704 * KIB,
                end: 2 * MIB
            }
        );
        assert_eq!(calls.iter().filter(|range| range.start == 0).count(), 1);
        assert_eq!(fs::read(destination).unwrap(), pattern(0, 8 * MIB));
    });
}

#[test]
fn http2_splits_without_a_weighted_share() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let destination = root.path().join("file");
        let network = PacedNetwork::new(4 * MIB);
        engine(DownloadProtocol::Http2, 4)
            .download(&network, job(&destination, &[PRIMARY], network.total))
            .await
            .unwrap();
        assert_eq!(
            network.requests.borrow()[0],
            ByteRange {
                start: 0,
                end: 4 * MIB
            }
        );
        let mut starts: Vec<_> = network.requests.borrow()[1..]
            .iter()
            .map(|range| range.start)
            .collect();
        starts.sort_unstable();
        assert_eq!(starts, [MIB, 2 * MIB, 3 * MIB]);
        assert_eq!(fs::read(destination).unwrap(), pattern(0, network.total));
    });
}

#[test]
fn uneven_streams_cover_every_byte_of_an_unaligned_file() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let destination = root.path().join("file");
        let network = PacedNetwork::new(3 * MIB + 777);
        engine(DownloadProtocol::Http1, 4)
            .download(&network, job(&destination, &[PRIMARY], network.total))
            .await
            .unwrap();
        assert_eq!(fs::read(destination).unwrap(), pattern(0, network.total));
    });
}

fn engine(protocol: DownloadProtocol, connections: usize) -> DownloadEngine {
    let connections = NonZeroUsize::new(connections).unwrap();
    DownloadEngine::new(DownloadPolicy {
        connections,
        connections_per_file: connections,
        protocol,
        ..DownloadPolicy::default()
    })
}

struct PacedNetwork {
    total: u64,
    requests: RefCell<Vec<ByteRange>>,
}

impl PacedNetwork {
    fn new(total: u64) -> Self {
        Self {
            total,
            requests: RefCell::default(),
        }
    }
}

impl Network for PacedNetwork {
    async fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
        panic!("expected streaming")
    }

    async fn open_download(
        &self,
        url: &str,
        _: DownloadProtocol,
        range: Option<RangeRequest<'_>>,
    ) -> Result<DownloadResponse<impl DownloadBody>, FetchError> {
        let interval = range.map(|request| request.interval);
        if let Some(interval) = interval {
            self.requests.borrow_mut().push(interval);
        }
        Ok(DownloadResponse {
            range: interval.map(|interval| ResponseRange {
                interval,
                total: self.total,
            }),
            length: None,
            representation: Some(representation(url, Some(OLD_TAG))),
            body: PacedBody::new(interval, self.total),
        })
    }
}

struct PacedBody {
    interval: Option<ByteRange>,
    pace: Duration,
    chunk: u64,
}

impl PacedBody {
    fn new(interval: Option<ByteRange>, total: u64) -> Self {
        let start = interval.map_or(0, |range| range.start);
        let (millis, chunk) = match (total, start) {
            (total, 0) if total == 8 * MIB => (300, 64 * KIB),
            (total, start) if total == 8 * MIB && start == 4 * MIB => (500, 512 * KIB),
            (_, 0) => (200, 128 * KIB),
            _ => (250, 512 * KIB),
        };
        Self {
            interval,
            pace: Duration::from_millis(millis),
            chunk,
        }
    }
}

impl DownloadBody for PacedBody {
    async fn next_chunk(&mut self) -> Result<Option<Bytes>, FetchError> {
        let Some(interval) = &mut self.interval else {
            return pending().await;
        };
        if interval.start == interval.end {
            return Ok(None);
        }
        tokio::time::sleep(self.pace).await;
        let end = interval.end.min(interval.start + self.chunk);
        let bytes = pattern(interval.start, end);
        interval.start = end;
        Ok(Some(bytes.into()))
    }
}

fn pattern(start: u64, end: u64) -> Vec<u8> {
    (start..end).map(|offset| (offset % 251) as u8).collect()
}
