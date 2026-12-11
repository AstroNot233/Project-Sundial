// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    future::pending,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use reqwest::{
    Client, Method, StatusCode,
    dns::{Addrs, Name, Resolve, Resolving},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

use super::{MetadataError, MetadataHttp, MetadataMethod, send_api_request};
use crate::{Network, ReqwestNetwork};

const REQUEST_BUDGET: Duration = Duration::from_secs(2);

#[tokio::test]
async fn retries_disconnected_catalog_reads_once() {
    for method in [Method::GET, Method::HEAD] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/project", listener.local_addr().unwrap());
        let server = tokio::spawn(disconnect_then_respond(listener));

        let response = send_api_request(client().request(method, url), Some(REQUEST_BUDGET))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        server.await.unwrap();
    }
}

#[tokio::test]
async fn a_connection_timeout_retries_within_the_request_budget() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let client = Client::builder()
        .no_proxy()
        .dns_resolver(Arc::new(StallFirstLookup {
            address,
            stalled: AtomicBool::new(false),
        }))
        .connect_timeout(Duration::from_millis(250))
        .timeout(REQUEST_BUDGET)
        .build()
        .unwrap();
    let url = format!("http://catalog.test:{}/project", address.port());
    let server = tokio::spawn(async move { respond_ok(&listener).await });

    let response = send_api_request(client.get(url), Some(REQUEST_BUDGET))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    server.await.unwrap();
}

struct StallFirstLookup {
    address: SocketAddr,
    stalled: AtomicBool,
}

impl Resolve for StallFirstLookup {
    fn resolve(&self, _: Name) -> Resolving {
        if !self.stalled.swap(true, Ordering::Relaxed) {
            return Box::pin(pending());
        }
        let addresses: Addrs = Box::new(std::iter::once(self.address));
        Box::pin(async { Ok(addresses) })
    }
}

async fn disconnect_then_respond(listener: TcpListener) {
    drop(read_request(&listener).await);
    respond_ok(&listener).await;
}

async fn respond_ok(listener: &TcpListener) {
    read_request(listener)
        .await
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
}

#[tokio::test]
async fn an_injected_metadata_client_does_not_retry_without_a_known_budget() {
    let (url, server) = serve_after_disconnect().await;
    let result = MetadataHttp::new(client())
        .send(
            MetadataMethod::Get,
            url.parse().unwrap(),
            "application/json",
        )
        .await;
    assert!(matches!(result, Err(MetadataError::Transport)));
    assert!(!server.await.unwrap());
}

#[tokio::test]
async fn an_injected_buffered_client_does_not_retry_without_a_known_budget() {
    let (url, server) = serve_after_disconnect().await;
    assert!(ReqwestNetwork::new(client()).fetch(&url).await.is_err());
    assert!(!server.await.unwrap());
}

async fn serve_after_disconnect() -> (String, tokio::task::JoinHandle<bool>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/project", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        drop(read_request(&listener).await);
        tokio::time::timeout(Duration::from_secs(1), respond_ok(&listener))
            .await
            .is_ok()
    });
    (url, server)
}

#[tokio::test]
async fn a_disconnected_post_is_not_replayed() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/project", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        drop(read_request(&listener).await);
        listener
    });

    let error = send_api_request(client().post(url), Some(REQUEST_BUDGET))
        .await
        .unwrap_err();
    assert!(!error.is_timeout());
    let listener = server.await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn consuming_the_request_deadline_does_not_start_another_attempt() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/project", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let stream = read_request(&listener).await;
        (listener, stream)
    });
    let budget = Duration::from_millis(250);
    let request = client().get(url).timeout(budget);

    let error = send_api_request(request, Some(REQUEST_BUDGET))
        .await
        .unwrap_err();
    assert!(error.is_timeout());
    let (listener, _stream) = server.await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
}

fn client() -> Client {
    Client::builder()
        .no_proxy()
        .timeout(REQUEST_BUDGET)
        .build()
        .unwrap()
}

async fn read_request(listener: &TcpListener) -> TcpStream {
    let (stream, _) = listener.accept().await.unwrap();
    let mut lines = BufReader::new(stream).lines();
    while lines
        .next_line()
        .await
        .unwrap()
        .is_some_and(|line| !line.is_empty())
    {}
    lines.into_inner().into_inner()
}
