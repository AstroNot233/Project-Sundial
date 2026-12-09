// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::time::Duration;

use reqwest::{Client, Method, StatusCode};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

use super::send_catalog_request;

#[tokio::test]
async fn retries_disconnected_catalog_reads_once() {
    for method in [Method::GET, Method::HEAD] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/project", listener.local_addr().unwrap());
        let server = tokio::spawn(disconnect_then_respond(listener));

        let response = send_catalog_request(client().request(method, url))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        server.await.unwrap();
    }
}

async fn disconnect_then_respond(listener: TcpListener) {
    drop(read_request(&listener).await);
    read_request(&listener)
        .await
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
}

#[tokio::test]
async fn a_disconnected_post_is_not_replayed() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/project", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        drop(read_request(&listener).await);
        listener
    });

    let error = send_catalog_request(client().post(url)).await.unwrap_err();
    assert!(!error.is_timeout());
    let listener = server.await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
}

fn client() -> Client {
    Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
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
