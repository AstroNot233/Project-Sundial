// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_download_spi::{DownloadJob, ExtraDigest, FileDownloader, PackOrigins};
use axlauncher_storage::DataDir;
use url::Url;

use super::super::curseforge::FileHash;
use super::super::{downloads::for_pack, on_worker};

/// A published file and the provider metadata used to verify its download.
#[derive(Clone)]
pub struct VersionFile {
    name: String,
    source: Option<Source>,
}

#[derive(Clone)]
struct Source {
    url: Url,
    origins: PackOrigins,
    size: u64,
    sha1: Option<String>,
    digest: Option<ExtraDigest>,
}

impl VersionFile {
    pub(super) fn modrinth(file: super::super::modrinth::VersionFile) -> Self {
        let source = Source::modrinth(&file);
        Self {
            name: file.filename,
            source,
        }
    }

    pub(super) fn curseforge(file: &super::super::curseforge::File) -> Self {
        Self {
            name: file.file_name.clone(),
            source: Source::curseforge(file),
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
    pub fn download(&self, data: DataDir, destination: &Path) -> Result<(), String> {
        let source = self
            .source
            .as_ref()
            .ok_or("No direct download is available for this file.")?;
        let downloader = for_pack(data, source.origins);
        on_worker(source.download(&downloader, destination)).map_err(|error| error.to_string())?
    }
}

impl Source {
    fn modrinth(file: &super::super::modrinth::VersionFile) -> Option<Self> {
        let origins = PackOrigins::Modrinth;
        let url = allowed_url(origins, &file.url)?;
        let sha1 = file
            .hashes
            .sha1
            .as_deref()
            .map(|value| parse_digest::<20>(value).map(hex::encode))
            .transpose()
            .ok()?;
        let digest = file
            .hashes
            .sha512
            .as_deref()
            .map(|value| parse_digest(value).map(ExtraDigest::sha512))
            .transpose()
            .ok()?;
        (sha1.is_some() || digest.is_some()).then_some(Self {
            url,
            origins,
            size: file.size,
            sha1,
            digest,
        })
    }

    fn curseforge(file: &super::super::curseforge::File) -> Option<Self> {
        if !file.is_available {
            return None;
        }
        let origins = PackOrigins::CurseForge;
        let sha1 = file
            .hashes
            .iter()
            .find(|hash| hash.algo == FileHash::SHA1)
            .map(|hash| parse_digest::<20>(&hash.value).map(hex::encode))
            .transpose()
            .ok()?;
        let digest = file
            .hashes
            .iter()
            .find(|hash| hash.algo == FileHash::MD5)
            .map(|hash| parse_digest(&hash.value).map(ExtraDigest::Md5))
            .transpose()
            .ok()?;
        if sha1.is_none() && digest.is_none() {
            return None;
        }
        let url = file
            .download_url
            .as_deref()
            .and_then(|url| allowed_url(origins, url))
            .or_else(|| PackOrigins::curseforge_file_url(file.id, &file.file_name))?;
        Some(Self {
            url,
            origins,
            size: file.file_length,
            sha1,
            digest,
        })
    }

    async fn download(
        &self,
        downloader: &impl FileDownloader,
        destination: &Path,
    ) -> Result<(), String> {
        downloader
            .download(
                DownloadJob {
                    sources: &[self.url.as_str()],
                    destination,
                    sha1: self.sha1.as_deref(),
                    sha1_alternatives: &[],
                    size: Some(self.size),
                    batch: false,
                },
                self.digest,
            )
            .await
            .map_err(|error| error.to_string())
    }
}

fn allowed_url(origins: PackOrigins, url: &str) -> Option<Url> {
    Url::parse(url.trim())
        .ok()
        .filter(|url| origins.allows(url, false))
}

fn parse_digest<const SIZE: usize>(hex: &str) -> Result<[u8; SIZE], hex::FromHexError> {
    let mut bytes = [0; SIZE];
    hex::decode_to_slice(hex, &mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/src/desktop/content_catalog/download.rs"]
mod tests;
