// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::cell::RefCell;
use std::sync::Mutex;

use axlauncher_network_spi::ServiceHost;
use reqwest::dns::{Name, Resolve, Resolving};

use super::mirrors::fetch_alternate;

/// SHA-1 of the empty input, as `sha1sum` reports it.
const EMPTY_SHA1: &str = "da39a3ee5e6b4b0d3255bfef95601890afd80709";
/// SHA-1 of `abc`, as `sha1sum` reports it.
const ABC_SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

#[test]
fn verify_accepts_a_matching_hash_in_either_case() {
    assert!(verify(b"", EMPTY_SHA1));
    assert!(verify(b"", &EMPTY_SHA1.to_uppercase()));
    assert!(verify(b"abc", ABC_SHA1));
    assert!(verify(b"abc", &ABC_SHA1.to_uppercase()));
}

#[test]
fn verify_rejects_a_different_hash() {
    assert!(!verify(b"", ABC_SHA1));
    assert!(!verify(b"abc", EMPTY_SHA1));
    let zeros = "0".repeat(EMPTY_SHA1.len());
    assert!(!verify(b"", &zeros));
}

#[test]
fn a_client_error_keeps_the_body_that_explains_it() {
    assert_eq!(
        status_error(reqwest::StatusCode::NOT_FOUND, b"no such version".to_vec()),
        FetchError::Rejected {
            status: 404,
            body: b"no such version".to_vec(),
        }
    );
    assert_eq!(
        status_error(reqwest::StatusCode::BAD_REQUEST, b"[]".to_vec()),
        FetchError::Rejected {
            status: 400,
            body: b"[]".to_vec(),
        }
    );
}

#[test]
fn a_server_error_is_retryable_and_does_not_keep_its_page() {
    assert_eq!(
        status_error(reqwest::StatusCode::INTERNAL_SERVER_ERROR, Vec::new()),
        FetchError::Retryable("HTTP 500 Internal Server Error".into())
    );
}

#[tokio::test]
async fn buffered_fallback_checks_content_and_keeps_the_upstream_error_on_total_failure() {
    let calls = RefCell::new(Vec::new());
    let mirror = |preferred| {
        Some(DownloadMirror {
            url: "mirror".into(),
            preferred,
        })
    };
    let result = fetch_alternate("upstream", mirror(true), async |source| {
        calls.borrow_mut().push(source.to_owned());
        (source == "upstream")
            .then_some(b"valid")
            .ok_or("bad digest")
    })
    .await;
    assert_eq!(result, Ok(b"valid"));
    assert_eq!(calls.take(), ["mirror", "upstream"]);

    let result = fetch_alternate("upstream", mirror(false), async |source| {
        calls.borrow_mut().push(source.to_owned());
        Err::<(), _>(source.to_owned())
    })
    .await;
    assert_eq!(result, Err("upstream".into()));
    assert_eq!(calls.take(), ["upstream", "mirror"]);

    let result = fetch_alternate("upstream", mirror(false), async |source| {
        calls.borrow_mut().push(source.to_owned());
        Ok::<_, ()>(())
    })
    .await;
    assert_eq!(result, Ok(()));
    assert_eq!(calls.into_inner(), ["upstream"]);
}

#[tokio::test]
async fn a_connection_failure_reaches_the_mirror_without_retrying_the_same_host() {
    let upstream = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
    let mirror = "bmclapi.example.invalid";
    let resolver = Arc::new(FailingResolver::default());
    let client = reqwest::Client::builder()
        .no_proxy()
        .dns_resolver(resolver.clone())
        .timeout(METADATA_TIMEOUT)
        .build()
        .unwrap();
    let mut network = ReqwestNetwork::new(client);
    network.metadata_timeout = Some(METADATA_TIMEOUT);
    network.mirrors = Some(Arc::new(mirrors::Mirrors::new(MirrorSettings {
        hosts: MirrorHosts {
            bmclapi: ServiceHost::parse(mirror),
            ..MirrorHosts::default()
        },
        ..MirrorSettings::default()
    })));
    assert!(
        !network
            .alternate(upstream, FetchKind::Metadata)
            .unwrap()
            .preferred
    );
    assert!(network.fetch(upstream).await.is_err());
    assert_eq!(
        resolver.hosts.lock().unwrap().as_slice(),
        ["piston-meta.mojang.com", mirror]
    );
}

#[derive(Default)]
struct FailingResolver {
    hosts: Mutex<Vec<String>>,
}

impl Resolve for FailingResolver {
    fn resolve(&self, host: Name) -> Resolving {
        self.hosts.lock().unwrap().push(host.as_str().to_owned());
        Box::pin(async { Err(io::Error::from(io::ErrorKind::NotFound).into()) })
    }
}

#[tokio::test]
async fn file_clients_are_built_on_the_first_transfer_and_shared_by_clones() {
    let network =
        ReqwestNetwork::desktop_with_mirrors(MirrorSettings::default(), DnsResolution::System)
            .unwrap();
    let clone = network.clone();
    assert!(!network.files.is_built());
    assert!(
        network
            .open_download("http://127.0.0.1:9/file", DownloadProtocol::Http1, None)
            .await
            .is_err()
    );
    assert!(network.files.is_built());
    assert!(clone.files.is_built());
}
