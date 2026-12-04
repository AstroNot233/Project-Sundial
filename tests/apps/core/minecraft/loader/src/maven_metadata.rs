// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

const DIGEST: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

struct SidecarNetwork(Result<Vec<u8>, FetchError>);

impl Network for SidecarNetwork {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        assert!(url.ends_with(".jar.sha1"));
        self.0.clone()
    }
}

fn missing() -> FetchError {
    FetchError::Rejected {
        status: 404,
        body: Vec::new(),
    }
}

#[test]
fn a_missing_sidecar_allows_an_installer_without_a_digest() {
    let installer = locate_fixture(&SidecarNetwork(Err(missing()))).unwrap();
    assert_eq!(installer.sha1, None);
}

#[test]
fn a_malformed_sidecar_is_rejected() {
    let network = SidecarNetwork(Ok(b"a digest that is not SHA-1".to_vec()));
    assert!(matches!(
        locate_fixture(&network),
        Err(LoaderError::Malformed { .. })
    ));
}

struct StaleMirror;

impl Network for StaleMirror {
    async fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
        unreachable!()
    }

    async fn fetch_with<T, E>(
        &self,
        url: &str,
        kind: FetchKind,
        accept: impl Fn(Result<Vec<u8>, FetchError>) -> Result<T, E>,
    ) -> Result<T, E> {
        assert!(url.ends_with(".jar.sha1"));
        assert_eq!(kind, FetchKind::UnverifiedMetadata);
        assert!(accept(Err(missing())).is_err());
        accept(Ok(
            format!(" {}  installer.jar\n", DIGEST.to_uppercase()).into_bytes()
        ))
    }
}

#[test]
fn a_missing_mirror_sidecar_falls_back_to_the_official_one() {
    assert_eq!(
        locate_fixture(&StaleMirror).unwrap().sha1.as_deref(),
        Some(DIGEST)
    );
}

fn locate_fixture(network: &impl Network) -> Result<LoaderInstaller, LoaderError> {
    let target = target(LoaderKind::Forge, "1.20.1").unwrap();
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(locate(network, &target, "1.20.1-47.4.0"))
}
