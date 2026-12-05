// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_worker::Cancellation;
use futures::{FutureExt, poll};
use tokio::sync::oneshot;

use super::*;
use crate::retry_tests::{PRIMARY, Script, job, paused, whole};
use crate::test_tempfile;
use std::time::Duration;

#[test]
fn cancelling_during_verification_waits_for_disk_work_without_publishing() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let destination = root.path().join("file");
        let engine = DownloadEngine::default();
        let network = Script(
            |_: &str, _: Option<axlauncher_network_spi::RangeRequest<'_>>| {
                Ok(whole(b"new".as_slice(), false))
            },
        );
        let (started, observed) = oneshot::channel();
        let (release, waiting) = std::sync::mpsc::channel();
        let verify = blocked_verification(started, waiting);
        let cancel = Cancellation::default();
        let written = Arc::default();
        let mut operation = engine
            .download_job(
                &network,
                job(&destination, &[PRIMARY], 3),
                Some(&verify),
                cancel.cancelled(),
                || cancel.begin_commit(),
                &written,
            )
            .boxed_local();
        let result = futures::future::select(&mut operation, observed).await;
        assert!(matches!(
            result,
            futures::future::Either::Right((Ok(()), _))
        ));
        cancel.cancel();
        assert!(poll!(&mut operation).is_pending());
        release.send(()).unwrap();
        assert_eq!(
            operation.await.unwrap_err().to_string(),
            "Download cancelled."
        );
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    });
}

fn blocked_verification(
    started: oneshot::Sender<()>,
    waiting: std::sync::mpsc::Receiver<()>,
) -> Verification {
    let signal = std::sync::Mutex::new(Some((started, waiting)));
    Arc::new(move |_| {
        let (started, waiting) = signal.lock().unwrap().take().unwrap();
        started.send(()).unwrap();
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        Ok(())
    })
}

#[test]
fn cancellation_after_the_commit_point_reports_the_publication_result() {
    paused(async {
        let root = test_tempfile::tempdir().unwrap();
        let destination = root.path().join("file");
        let engine = DownloadEngine::default();
        let network = Script(
            |_: &str, _: Option<axlauncher_network_spi::RangeRequest<'_>>| {
                Ok(whole(b"new".as_slice(), false))
            },
        );
        let cancel = Cancellation::default();
        let publish = || {
            assert!(cancel.begin_commit());
            cancel.cancel();
            true
        };
        engine
            .download_job(
                &network,
                job(&destination, &[PRIMARY], 3),
                None,
                cancel.cancelled(),
                publish,
                &Arc::default(),
            )
            .await
            .unwrap();
        assert!(cancel.is_saving());
        assert_eq!(std::fs::read(destination).unwrap(), b"new");
    });
}
