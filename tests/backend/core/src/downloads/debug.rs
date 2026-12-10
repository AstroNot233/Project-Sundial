// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::Duration;

use super::*;
use crate::desktop::{
    downloads::TaskState, events::DesktopLifecycle, on_test_runtime, settings::SettingsSnapshot,
};

#[test]
fn a_probe_saves_the_http1_response_under_the_data_root() {
    let root = tempfile::tempdir().unwrap();
    let destination = DataDir::isolated(root.path())
        .unwrap()
        .path(DataPath::DownloadProbe)
        .to_owned();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/file", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || serve_http1(listener));
    let network = axlauncher_network::ReqwestNetwork::desktop().unwrap();
    let downloader = axlauncher_download_engine::Direct(&network);
    on_test_runtime(transfer(
        &downloader,
        &url,
        &destination,
        DownloadMode::Standalone,
    ))
    .unwrap()
    .unwrap();
    assert_eq!(std::fs::read(&destination).unwrap(), b"ok");
    server.join().unwrap();
}

fn serve_http1(listener: TcpListener) {
    let (mut socket, _) = listener.accept().unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut lines = BufReader::new(&socket).lines();
    assert_eq!(lines.next().unwrap().unwrap(), "GET /file HTTP/1.1");
    assert!(lines.map(Result::unwrap).any(|line| line.is_empty()));
    socket
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
        .unwrap();
}

#[test]
fn cancelling_a_probe_keeps_the_previous_completed_file() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let destination = data.path(DataPath::DownloadProbe).to_owned();
    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
    std::fs::write(&destination, b"previous").unwrap();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let center = lifecycle.events().download_center();
    let (id, run) = probe(
        &center,
        &data.into(),
        &SettingsSnapshot::download_options(None),
        "Probe",
        "http://127.0.0.1:1/file".into(),
    )
    .unwrap();
    assert!(center.cancel(id));

    assert!(matches!(run(), Err(ProbeError::Cancelled)));
    assert_eq!(
        center.snapshot().1.first().unwrap().state(),
        TaskState::Cancelled
    );
    assert_eq!(std::fs::read(destination).unwrap(), b"previous");
}

#[test]
fn a_failed_link_does_not_prevent_other_outputs() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let directory = axlauncher_storage::new_download_debug_batch(&data).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/file", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || serve_http1(listener));
    let (report, mut outcomes) = mpsc::unbounded_channel();
    let network = axlauncher_network::ReqwestNetwork::desktop().unwrap();
    let downloader = axlauncher_download_engine::Direct(&network);
    let (cancelled, failed) = on_test_runtime(transfer_batch(
        &directory,
        vec![(1, url), (3, "invalid-url".into())],
        &downloader,
        Cancellation::default(),
        report,
        2,
    ))
    .unwrap();
    assert!(!cancelled && failed);
    let mut finished = [outcomes.try_recv().unwrap(), outcomes.try_recv().unwrap()];
    finished.sort_by_key(|(line, _)| *line);
    assert!(matches!(finished, [(1, Ok(())), (3, Err(_))]));
    assert_eq!(std::fs::read(directory.join("1.bin")).unwrap(), b"ok");
    assert!(!directory.join("3.bin").exists());
    assert_ne!(
        directory,
        axlauncher_storage::new_download_debug_batch(&data).unwrap()
    );
    server.join().unwrap();
}

#[test]
fn cancelling_a_batch_preserves_a_completed_file_and_drains_the_in_flight_transfer() {
    let root = tempfile::tempdir().unwrap();
    let marker = root.path().join("settled");
    let cancellation = Cancellation::default();
    let downloader = CancelAfterFirst {
        cancellation: cancellation.clone(),
        marker: marker.clone(),
    };
    let (report, mut outcomes) = mpsc::unbounded_channel();
    let (cancelled, failed) = on_test_runtime(transfer_batch(
        root.path(),
        vec![
            (1, "ok".into()),
            (2, "stall".into()),
            (3, "not admitted".into()),
        ],
        &downloader,
        cancellation,
        report,
        2,
    ))
    .unwrap();
    assert!(cancelled && !failed);
    assert_eq!(outcomes.try_recv().unwrap(), (1, Ok(())));
    assert!(outcomes.try_recv().is_err());
    assert_eq!(std::fs::read(root.path().join("1.bin")).unwrap(), b"ok");
    assert!(marker.is_file());
    assert!(!root.path().join("3.bin").exists());
}

struct CancelAfterFirst {
    cancellation: Cancellation,
    marker: PathBuf,
}

impl FileDownloader for CancelAfterFirst {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        _: Option<axlauncher_download_spi::ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        match job.sources.first().copied() {
            Some("ok") => {
                std::fs::write(job.destination, b"ok").unwrap();
                self.cancellation.cancel();
                Ok(())
            }
            Some("stall") => {
                self.cancellation.cancelled().await;
                std::fs::write(&self.marker, b"settled").unwrap();
                Err(DownloadFailure::Cancelled)
            }
            _ => panic!("new transfer admitted after cancellation"),
        }
    }

    fn batch<'a>(
        &'a self,
        files: &'a [axlauncher_download_spi::MissingFile],
        concurrency: usize,
    ) -> impl futures::Stream<Item = axlauncher_download_spi::DownloadOutcome> + 'a {
        axlauncher_download_spi::batch(self, files, concurrency)
    }
}
