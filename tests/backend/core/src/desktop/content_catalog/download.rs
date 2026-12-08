// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_download_spi::{DownloadJob, ExtraDigest, PackOrigins};
use axlauncher_spi::modrinth;
use url::Url;

use super::super::super::curseforge;
use super::*;

const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const SHA512: &str = concat!(
    "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a",
    "2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
);
const MODRINTH_URL: &str = "https://cdn.modrinth.com/data/project/versions/version/client.jar";
const CURSEFORGE_URL: &str = "https://edge.forgecdn.net/files/1/2/client.jar";

#[test]
fn curseforge_accepts_mediafilez_for_downloads_over_https() {
    let target = Url::parse("https://mediafilez.forgecdn.net/files/1/2/client.jar").unwrap();
    assert!(PackOrigins::CurseForge.allows(&target, true));
    assert!(PackOrigins::CurseForge.allows(&target, false));
    assert!(!PackOrigins::Modrinth.allows(&target, true));
    let plain = Url::parse("http://mediafilez.forgecdn.net/files/1/2/client.jar").unwrap();
    assert!(!PackOrigins::CurseForge.allows(&plain, true));
}

#[tokio::test]
async fn modrinth_download_passes_provider_digests_and_the_selected_destination() {
    let file = VersionFile::modrinth(modrinth_file(MODRINTH_URL));
    assert_eq!(file.suggested_name(), Some("client.jar"));
    assert_eq!(file.size(), 3);
    assert!(file.is_primary());
    assert!(file.download_available());
    let source = file.source.unwrap();
    assert!(source.origins == PackOrigins::Modrinth);
    assert!(matches!(source.digest, Some(ExtraDigest::Sha512(..))));
    download(
        &source,
        &CheckTransfer(MODRINTH_URL),
        Path::new("chosen.jar"),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn curseforge_uses_only_available_provider_downloads() {
    let mut published = curseforge_file();
    let file = VersionFile::curseforge(&published);
    let source = file.source.unwrap();
    assert!(source.origins == PackOrigins::CurseForge);
    assert!(matches!(source.digest, Some(ExtraDigest::Md5(_))));
    download(
        &source,
        &CheckTransfer(CURSEFORGE_URL),
        Path::new("chosen.jar"),
    )
    .await
    .unwrap();

    published.is_available = false;
    assert!(!VersionFile::curseforge(&published).download_available());
}

#[test]
fn curseforge_derives_an_official_url_only_for_a_verifiable_file() {
    let mut published = curseforge_file();
    published.download_url = None;
    published.id = 1_234_005;
    published.file_name = "client + resource.jar".into();
    let source = VersionFile::curseforge(&published).source.unwrap();
    assert_eq!(
        source.url.as_str(),
        "https://edge.forgecdn.net/files/1234/5/client%20%2B%20resource.jar"
    );
    assert_eq!(source.sha1.as_deref(), Some(SHA1));
    assert!(matches!(source.digest, Some(ExtraDigest::Md5(_))));

    published.file_name = "../outside.jar".into();
    assert!(!VersionFile::curseforge(&published).download_available());

    published = curseforge_file();
    published.hashes.clear();
    assert!(!VersionFile::curseforge(&published).download_available());
    published.download_url = None;
    assert!(!VersionFile::curseforge(&published).download_available());
}

#[test]
fn invalid_sources_and_path_shaped_filenames_are_rejected_at_the_boundary() {
    let mut published = modrinth_file("https://example.invalid/client.jar");
    published.filename = "../../outside.jar".into();
    let file = VersionFile::modrinth(published);
    assert!(!file.download_available());
    assert!(file.suggested_name().is_none());

    let mut published = modrinth_file(MODRINTH_URL);
    published.hashes.sha1 = Some("bad digest".into());
    assert!(!VersionFile::modrinth(published).download_available());
}

struct CheckTransfer(&'static str);

impl FileDownloader for CheckTransfer {
    async fn download(
        &self,
        job: DownloadJob<'_>,
        digest: Option<ExtraDigest>,
    ) -> Result<(), axlauncher_download_spi::DownloadFailure> {
        assert_eq!(job.sources, &[self.0]);
        assert_eq!(job.destination, Path::new("chosen.jar"));
        assert_eq!(job.sha1, Some(SHA1));
        assert_eq!(job.size, Some(3));
        let digest = digest.unwrap();
        assert!(digest.verify(&b"abc"[..]).is_ok());
        assert!(digest.verify(&b"different"[..]).is_err());
        Ok(())
    }
}

fn modrinth_file(url: &str) -> modrinth::VersionFile {
    modrinth::VersionFile {
        filename: "client.jar".into(),
        url: url.into(),
        size: 3,
        primary: true,
        file_type: None,
        hashes: modrinth::VersionHashes {
            sha1: Some(SHA1.into()),
            sha512: Some(SHA512.into()),
        },
    }
}

fn curseforge_file() -> curseforge::File {
    curseforge::File {
        id: 2,
        mod_id: 1,
        game_id: 432,
        display_name: "Example".into(),
        file_name: "client.jar".into(),
        file_length: 3,
        download_url: Some(CURSEFORGE_URL.into()),
        is_available: true,
        game_versions: vec![],
        file_date: None,
        file_fingerprint: None,
        release_type: None,
        download_count: None,
        is_server_pack: None,
        server_pack_file_id: None,
        sortable_game_versions: vec![],
        dependencies: vec![],
        hashes: vec![
            curseforge::FileHash {
                algo: 1,
                value: SHA1.into(),
            },
            curseforge::FileHash {
                algo: 2,
                value: "900150983cd24fb0d6963f7d28e17f72".into(),
            },
        ],
    }
}
