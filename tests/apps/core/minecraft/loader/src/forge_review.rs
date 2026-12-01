// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::cell::RefCell;

const SHORT: &str = "1.7.10-10.13.4.1614";
const LONG: &str = "1.7.10-10.13.4.1614-1.7.10";
const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

struct ForgeNetwork(RefCell<Vec<String>>);

impl Network for ForgeNetwork {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.0.borrow_mut().push(url.into());
        if url == PROMOTIONS {
            return Ok(br#"{"promos":{"1.20.1-recommended":"47.4.28"}}"#.to_vec());
        }
        if url.ends_with("maven-metadata.xml") {
            return Ok(format!("<metadata><versioning><versions><version>{LONG}</version><version>1.20.1-47.4.28</version></versions></versioning></metadata>").into_bytes());
        }
        sidecar(url)
    }
}

fn sidecar(url: &str) -> Result<Vec<u8>, FetchError> {
    if url.ends_with(&format!("forge-{LONG}-installer.jar.sha1")) {
        return Err(FetchError::HttpRetryable {
            status: 503,
            retry_after: None,
        });
    }
    if url.ends_with(&format!("forge-{SHORT}-installer.jar.sha1")) {
        return Err(FetchError::Rejected {
            status: 404,
            body: Vec::new(),
        });
    }
    assert!(
        url.ends_with("forge-1.20.1-47.4.28-installer.jar.sha1"),
        "{url}"
    );
    Ok(SHA1.as_bytes().to_vec())
}

fn resolve(game: &str, pin: &str) -> (LoaderResolution, Vec<String>) {
    let api = ForgeApi::new(ForgeNetwork(RefCell::default()));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let resolved = runtime
        .block_on(api.resolve(LoaderRequest {
            game_version: game.into(),
            loader_version: Some(pin.into()),
        }))
        .unwrap();
    (resolved, api.network.0.into_inner())
}

#[test]
fn a_transient_alternate_checksum_error_keeps_the_primary_candidate() {
    let (resolved, requests) = resolve("1.7.10", "10.13.4.1614");
    let LoaderResolution::Installer {
        primary,
        alternate: None,
    } = resolved
    else {
        panic!("expected the primary installer only")
    };
    assert!(
        primary
            .url
            .ends_with(&format!("forge-{SHORT}-installer.jar"))
    );
    assert_eq!(primary.sha1, None);
    assert_eq!(requests.len(), 3);
}

#[test]
fn a_blank_forge_pin_uses_the_recommended_build() {
    for pin in ["", " \t"] {
        let (resolved, requests) = resolve("1.20.1", pin);
        let LoaderResolution::Installer { primary, .. } = resolved else {
            panic!("expected an installer")
        };
        assert!(primary.url.ends_with("forge-1.20.1-47.4.28-installer.jar"));
        assert_eq!(requests[0], PROMOTIONS);
    }
}
