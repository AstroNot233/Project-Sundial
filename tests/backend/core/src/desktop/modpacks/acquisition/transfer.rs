// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_download_spi::{DownloadFailure, DownloadMode, ExtraDigest};

use super::super::tests::fixture;
use super::*;

struct ModpackLane;

impl FileDownloader for ModpackLane {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        _: Option<ExtraDigest>,
    ) -> Result<(), DownloadFailure> {
        assert_eq!(job.mode, DownloadMode::ModpackFile);
        Ok(())
    }
}

#[test]
fn modpack_payloads_request_the_modpack_admission_lane() {
    let root = tempfile::tempdir().unwrap();
    let plan = fixture(root.path(), &[("fixture.jar", 3)]);
    let file = &plan.downloads()[0];

    futures::executor::block_on(download(&ModpackLane, root.path(), file)).unwrap();
}
