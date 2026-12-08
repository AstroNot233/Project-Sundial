// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_download_spi::{DownloadFailure, FileDownloader};
use axlauncher_instance_content::operations::DownloadSource;

use super::super::{
    downloads::{DownloadCenter, DownloadTaskKind, StageKind, TaskOutcome},
    on_worker,
};

#[derive(Debug, thiserror::Error)]
pub enum CatalogDownloadError {
    #[error("Download cancelled.")]
    Cancelled,
    #[error("{0}")]
    Failed(String),
}

/// A published file and the provider metadata used to verify its download.
#[derive(Clone)]
pub struct VersionFile {
    name: String,
    size: u64,
    primary: bool,
    source: Option<DownloadSource>,
}

impl VersionFile {
    pub(in crate::desktop) fn modrinth(file: axlauncher_spi::modrinth::VersionFile) -> Self {
        let source = DownloadSource::modrinth(&file);
        Self {
            name: file.filename,
            size: file.size,
            primary: file.primary,
            source,
        }
    }

    pub(super) fn curseforge(file: &super::super::curseforge::File) -> Self {
        Self {
            name: file.file_name.clone(),
            size: file.file_length,
            primary: true,
            source: DownloadSource::curseforge(file),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn is_primary(&self) -> bool {
        self.primary
    }

    pub fn download_available(&self) -> bool {
        self.source.is_some()
    }

    pub(in crate::desktop) fn has_sha1(&self) -> bool {
        self.source
            .as_ref()
            .and_then(DownloadSource::verified_sha1)
            .is_some()
    }

    /// A provider filename is offered only when it can be used as a single filename.
    pub fn suggested_name(&self) -> Option<&str> {
        let name = self.name();
        let forbidden = ['/', '\\', ':', '<', '>', '"', '|', '?', '*'];
        (!name.is_empty()
            && !name.ends_with(['.', ' '])
            && !name
                .chars()
                .any(|character| character.is_control() || forbidden.contains(&character)))
        .then_some(name)
    }

    /// Downloads to the user-selected destination through the embedded download worker.
    pub fn download(
        &self,
        data: super::super::data::DataRoot,
        center: &DownloadCenter,
        destination: &Path,
    ) -> Result<(), CatalogDownloadError> {
        let source = self.source.as_ref().ok_or_else(|| {
            CatalogDownloadError::Failed("No direct download is available for this file.".into())
        })?;
        let owner = center
            .begin(
                DownloadTaskKind::CatalogFile,
                self.name(),
                &[StageKind::ContentFiles],
            )
            .map_err(|error| CatalogDownloadError::Failed(error.to_string()))?;
        let stage = owner.stages().stage(StageKind::ContentFiles);
        stage.start();
        stage.set_expected(1, source.size);
        let downloader = stage
            .pack_downloader(&data.0, source.origins)
            .with_cancellation(owner.cancellation());
        let result = on_worker(download(source, &downloader, destination))
            .map_err(|error| CatalogDownloadError::Failed(error.to_string()))
            .and_then(|result| {
                result.map_err(|error| match error {
                    DownloadFailure::Cancelled => CatalogDownloadError::Cancelled,
                    error => CatalogDownloadError::Failed(error.to_string()),
                })
            });
        owner.finish(match result {
            Ok(()) => TaskOutcome::Completed,
            Err(CatalogDownloadError::Cancelled) => TaskOutcome::Cancelled,
            Err(CatalogDownloadError::Failed(_)) => TaskOutcome::Failed,
        });
        result
    }
}

async fn download(
    source: &DownloadSource,
    downloader: &impl FileDownloader,
    destination: &Path,
) -> Result<(), DownloadFailure> {
    source.download(downloader, destination).await
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/content_catalog/download.rs"]
mod tests;
