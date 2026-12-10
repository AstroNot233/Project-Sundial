// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_download_spi::DownloadMode;

use super::*;

#[test]
fn dropping_a_transfer_waits_for_the_engine_to_release_its_request() {
    let (sender, result) = tokio::sync::oneshot::channel();
    let (drained, wait) = mpsc::channel();
    let promoted = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let worker = Arc::clone(&promoted);
    let engine = std::thread::spawn(move || {
        while !sender.is_closed() {
            std::thread::yield_now();
        }
        worker.store(true, std::sync::atomic::Ordering::Release);
        drop(drained);
    });
    drop(TransferReply { result, wait });
    assert!(promoted.load(std::sync::atomic::Ordering::Acquire));
    engine.join().unwrap();
}

#[tokio::test]
async fn files_sharing_a_task_signal_leave_its_final_commit_available() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let source = format!("http://{}/file", listener.local_addr().unwrap());
    let server = tokio::spawn(serve_two_files(listener));
    let root = tempfile::tempdir().unwrap();
    let task = Cancellation::default();
    let downloads =
        Downloads::new(Route::Mirrors(MirrorSettings::default())).with_cancellation(task.clone());

    for name in ["first", "second"] {
        let destination = root.path().join(name);
        let job = DownloadJob {
            sources: &[&source],
            destination: &destination,
            sha1: None,
            sha1_alternatives: &[],
            size: Some(2),
            mode: DownloadMode::Standalone,
        };
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            downloads.download(job, None),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(std::fs::read(destination).unwrap(), b"ok");
        assert!(task.is_pending());
    }
    assert!(task.begin_commit());
    server.await.unwrap();
}

async fn serve_two_files(listener: tokio::net::TcpListener) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    for _ in 0..2 {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = String::new();
        let mut lines = BufReader::new(&mut socket);
        while lines.read_line(&mut request).await.unwrap() != 0 && !request.ends_with("\r\n\r\n") {}
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await
            .unwrap();
    }
}

#[test]
fn a_curseforge_route_adds_its_alternate_cdns_once() {
    let edge = "https://edge.forgecdn.net/files/1/2/test%20file.jar?token=abc";
    let media = "https://media.forgecdn.net/files/1/2/test%20file.jar?token=abc";
    let mediafilez = "https://mediafilez.forgecdn.net/files/1/2/test%20file.jar?token=abc";
    let job = DownloadJob {
        sources: &[edge, media],
        destination: std::path::Path::new("test.jar"),
        sha1: None,
        sha1_alternatives: &[],
        size: Some(3),
        mode: DownloadMode::Standalone,
    };
    assert_eq!(
        Route::Pack(PackOrigins::CurseForge).sources(&job),
        [edge, media, mediafilez]
    );
    assert_eq!(
        Route::Mirrors(MirrorSettings::default()).sources(&job),
        [edge, media]
    );
}

#[test]
fn routes_reuse_one_network_per_policy() {
    let route = Route::Pack(PackOrigins::Modrinth);
    route.network().unwrap();
    route.network().unwrap();
    let cached = ROUTES
        .lock()
        .unwrap()
        .iter()
        .filter(|((cached, _), _)| *cached == route)
        .count();
    assert_eq!(cached, 1);
}
