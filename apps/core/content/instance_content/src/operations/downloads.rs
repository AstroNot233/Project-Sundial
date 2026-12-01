// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;

use axlauncher_download_spi::{
    DownloadFailure, DownloadJob, ExtraDigest, FileDownloader, PackOrigins,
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
        })
    }

    pub fn verified_sha1(&self) -> Option<axlauncher_content_index::Sha1> {
        self.sha1.as_deref()?.parse().ok()
    }

    pub fn job<'a>(&'a self, destination: &'a Path, urls: &'a [&'a str]) -> DownloadJob<'a> {
        DownloadJob {
            sources: urls,
            destination,
            sha1: self.sha1.as_deref(),
            sha1_alternatives: &[],
            size: Some(self.size),
            batch: false,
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

/// The primary file, or the only file when the provider leaves it unmarked.
pub fn primary_file(version: &modrinth::Version) -> Option<&modrinth::VersionFile> {
    version.files.iter().find(|file| file.primary).or_else(|| {
        let [file] = version.files.as_slice() else {
            return None;
        };
        Some(file)
    })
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
