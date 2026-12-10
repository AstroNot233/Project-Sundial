// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_download_spi::{DownloadFailure, DownloadJob, FileDownloader};
use std::path::PathBuf;

use axlauncher_spi::LoaderInstaller;
use axlauncher_storage::GameDir;

use super::{LoaderInstallError, PlaceError, safe_relative};

#[axlauncher_attributes::compat_scope]
pub(super) async fn download(
    downloader: &impl FileDownloader,
    game_root: &GameDir,
    primary: &LoaderInstaller,
    alternate: Option<&LoaderInstaller>,
) -> Result<Vec<u8>, LoaderInstallError> {
    let primary_path = destination(game_root, primary)?;
    let result = acquire(downloader, primary, primary_path).await;
    let path = match (result, alternate) {
        #[compat(
            reason = "Fall back to legacy Forge Maven installer coordinate with trailing Minecraft version on HTTP 404",
            remove_when = "Historical 4-component Forge builds with trailing game suffixes are dropped"
        )]
        (Err(DownloadFailure::NotFound(_)), Some(alternate)) => {
            let path = destination(game_root, alternate)?;
            acquire(downloader, alternate, path).await
        }
        (result, _) => result,
    }
    .map_err(|error| LoaderInstallError::Installer(error.to_string()))?;
    std::fs::read(path).map_err(|error| LoaderInstallError::Installer(error.to_string()))
}

fn destination(
    game_root: &GameDir,
    installer: &LoaderInstaller,
) -> Result<PathBuf, LoaderInstallError> {
    let path = safe_relative(&installer.path).ok_or_else(|| {
        LoaderInstallError::Place(PlaceError::InvalidPath {
            path: installer.path.clone(),
        })
    })?;
    Ok(game_root.libraries().join(path))
}

async fn acquire(
    downloader: &impl FileDownloader,
    installer: &LoaderInstaller,
    destination: PathBuf,
) -> Result<PathBuf, DownloadFailure> {
    downloader
        .download(
            DownloadJob {
                sources: &[&installer.url],
                destination: &destination,
                sha1: installer.sha1.as_deref(),
                sha1_alternatives: &[],
                size: None,
                mode: axlauncher_download_spi::DownloadMode::Standalone,
            },
            None,
        )
        .await?;
    Ok(destination)
}

#[cfg(test)]
#[path = "../../../../../../tests/backend/owners/installation/install_runtime/src/loader/installer.rs"]
mod tests;
