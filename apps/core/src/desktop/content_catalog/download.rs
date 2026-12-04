// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_download_spi::FileDownloader;
use axlauncher_instance_content::operations::DownloadSource;

use super::super::{downloads::for_pack, on_worker};

/// A published file and the provider metadata used to verify its download.
#[derive(Clone)]
pub struct VersionFile {
    name: String,
    source: Option<DownloadSource>,
}

impl VersionFile {
    pub(super) fn modrinth(file: super::super::modrinth::VersionFile) -> Self {
        let source = DownloadSource::modrinth(&file);
        Self {
            name: file.filename,
            source,
        }
    }

    pub(super) fn curseforge(file: &super::super::curseforge::File) -> Self {
        Self {
            name: file.file_name.clone(),
            source: DownloadSource::curseforge(file),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn download_available(&self) -> bool {
        self.source.is_some()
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
        data: impl Into<crate::desktop::data::DataRoot>,
        destination: &Path,
    ) -> Result<(), String> {
        let data = data.into().0;
        let source = self
            .source
            .as_ref()
            .ok_or("No direct download is available for this file.")?;
        let downloader = for_pack(data, source.origins);
        on_worker(download(source, &downloader, destination)).map_err(|error| error.to_string())?
    }
}

async fn download(
    source: &DownloadSource,
    downloader: &impl FileDownloader,
    destination: &Path,
) -> Result<(), String> {
    source
        .download(downloader, destination)
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/content_catalog/download.rs"]
mod tests;
