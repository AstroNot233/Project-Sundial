// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{LauncherLanguage, choices, initial_value};
use axlauncher_core::install::vanilla;
use axlauncher_core::network_spi::{FetchError, Network};
use axlauncher_ui::{SelectDelegate, SelectItem, SharedString};

struct MinecraftCatalogNetwork;

impl Network for MinecraftCatalogNetwork {
    async fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
        Ok(br#"{
            "latest": {"release": "26.3"},
            "versions": [
                {"id": "26.4-rc-1", "type": "snapshot", "url": "https://example.invalid/rc", "sha1": ""},
                {"id": "26.3", "type": "release", "url": "https://example.invalid/26.3", "sha1": ""},
                {"id": "1.20.1", "type": "release", "url": "https://example.invalid/1.20.1", "sha1": ""}
            ]
        }"#
        .to_vec())
    }
}

#[test]
fn rebuilding_choices_translates_labels_without_changing_version_ids() {
    let catalog = futures::executor::block_on(vanilla::versions(&MinecraftCatalogNetwork)).unwrap();
    for (language, release, candidate) in [
        (LauncherLanguage::English, "Release", "Release Candidate"),
        (LauncherLanguage::SimplifiedChinese, "发行版", "发布候选版"),
        (LauncherLanguage::English, "Release", "Release Candidate"),
    ] {
        let items = choices(&catalog, language);
        for (id, category) in [("26.3", release), ("26.4-rc-1", candidate)] {
            let index = items.position(&SharedString::from(id)).unwrap();
            let choice = items.item(index).unwrap();
            assert_eq!(choice.title().as_ref(), format!("{id} · {category}"));
            assert_eq!(choice.value().as_ref(), id);
        }
    }
}

#[test]
fn a_catalog_response_uses_the_manual_game_before_the_latest_release() {
    let catalog = futures::executor::block_on(vanilla::versions(&MinecraftCatalogNetwork)).unwrap();
    let items = choices(&catalog, LauncherLanguage::English);
    for (entered, expected, listed) in [
        ("", "26.3", true),
        (" 1.20.1 ", "1.20.1", true),
        ("unknown", "unknown", false),
    ] {
        let selected = initial_value(&catalog, entered);
        assert_eq!(selected.as_ref(), expected);
        assert_eq!(items.position(&selected).is_some(), listed);
    }
}
