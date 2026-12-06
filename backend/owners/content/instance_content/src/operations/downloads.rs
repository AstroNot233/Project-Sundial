// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};

use axlauncher_download_spi::{
    DownloadFailure, DownloadJob, DownloadMode, ExtraDigest, FileDownloader, MissingFile,
    PackOrigins,
};
use axlauncher_spi::{curseforge, modrinth};
use url::Url;

#[derive(Clone)]
pub struct DownloadSource {
    pub url: Url,
    pub origins: PackOrigins,
    pub size: u64,
    pub sha1: Option<String>,
    pub digest: Option<ExtraDigest>,
    pub fingerprint: Option<u32>,
}

impl DownloadSource {
    pub fn modrinth(file: &modrinth::VersionFile) -> Option<Self> {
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
            fingerprint: None,
        })
    }

    pub fn curseforge(file: &curseforge::File) -> Option<Self> {
        if !file.is_available {
            return None;
        }
        let origins = PackOrigins::CurseForge;
        let sha1 = file
            .hashes
            .iter()
            .find(|hash| hash.algo == curseforge::FileHash::SHA1)
            .map(|hash| parse_digest::<20>(&hash.value).map(hex::encode))
            .transpose()
            .ok()?;
        let digest = file
            .hashes
            .iter()
            .find(|hash| hash.algo == curseforge::FileHash::MD5)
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
            fingerprint: file.file_fingerprint,
        })
    }

    pub fn verified_sha1(&self) -> Option<axlauncher_content_index::Sha1> {
        self.sha1.as_deref()?.parse().ok()
    }

    /// A fingerprint tied to the same verified bytes as the SHA-1 lookup.
    pub fn verified_fingerprint(&self) -> Option<(axlauncher_content_index::Sha1, u32)> {
        let fingerprint = self
            .fingerprint
            .filter(|_| self.origins == PackOrigins::CurseForge)?;
        Some((self.verified_sha1()?, fingerprint))
    }

    pub fn job<'a>(&'a self, destination: &'a Path, urls: &'a [&'a str]) -> DownloadJob<'a> {
        DownloadJob {
            sources: urls,
            destination,
            sha1: self.sha1.as_deref(),
            sha1_alternatives: &[],
            size: Some(self.size),
            mode: axlauncher_download_spi::DownloadMode::Standalone,
        }
    }

    /// Carries the catalog's integrity checks into an engine batch.
    pub fn batch_file(&self, path: PathBuf) -> MissingFile {
        MissingFile {
            mode: DownloadMode::Batch,
            url: self.url.to_string(),
            path,
            sha1: self.sha1.clone(),
            sha1_alternatives: Vec::new(),
            digest: self.digest,
            size: Some(self.size),
        }
    }

    pub async fn download(
        &self,
        downloader: &impl FileDownloader,
        destination: &Path,
    ) -> Result<(), DownloadFailure> {
        downloader
            .download(self.job(destination, &[self.url.as_str()]), self.digest)
            .await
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
