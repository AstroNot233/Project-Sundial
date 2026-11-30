// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_download_spi::{DownloadJob, FileDownloader};
use axlauncher_spi::LoaderInstaller;
use axlauncher_storage::GameDir;

use super::{LoaderInstallError, PlaceError, safe_relative};

pub(super) async fn download(
    downloader: &impl FileDownloader,
    game_root: &GameDir,
    installer: &LoaderInstaller,
) -> Result<Vec<u8>, LoaderInstallError> {
    let path = safe_relative(&installer.path).ok_or_else(|| {
        LoaderInstallError::Place(PlaceError::InvalidPath {
            path: installer.path.clone(),
        })
    })?;
    let destination = game_root.root().join(path);
    downloader
        .download(
            DownloadJob {
                sources: &[&installer.url],
                destination: &destination,
                sha1: installer.sha1.as_deref(),
                sha1_alternatives: &[],
                size: None,
                batch: false,
            },
            None,
        )
        .await
        .map_err(LoaderInstallError::Installer)?;
    std::fs::read(destination).map_err(|error| LoaderInstallError::Installer(error.to_string()))
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/core/lib/installation/src/loader/installer.rs"]
mod tests;
