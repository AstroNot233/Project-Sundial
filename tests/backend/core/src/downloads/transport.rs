// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_download_spi::DownloadMode;

use super::*;

#[test]
fn a_curseforge_route_adds_its_alternate_cdns_once() {
    let edge = "https://edge.forgecdn.net/files/1/2/test%20file.jar?token=abc";
    let media = "https://media.forgecdn.net/files/1/2/test%20file.jar?token=abc";
    let mediafilez = "https://mediafilez.forgecdn.net/files/1/2/test%20file.jar?token=abc";
    let job = DownloadJob {
        sources: &[edge, media],
        destination: std::path::Path::new("test.jar"),
        sha1: None,
        sha1_alternatives: &[],
        size: Some(3),
        mode: DownloadMode::Standalone,
    };
    assert_eq!(
        Route::Pack(PackOrigins::CurseForge).sources(&job),
        [edge, media, mediafilez]
    );
    assert_eq!(
        Route::Mirrors(MirrorSettings::default()).sources(&job),
        [edge, media]
    );
}

#[test]
fn routes_reuse_one_network_per_policy() {
    let route = Route::Pack(PackOrigins::Modrinth);
    route.network().unwrap();
    route.network().unwrap();
    let cached = ROUTES
        .lock()
        .unwrap()
        .iter()
        .filter(|((cached, _), _)| *cached == route)
        .count();
    assert_eq!(cached, 1);
}
