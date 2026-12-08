// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::desktop::{
    content_catalog::Provider,
    downloads::{DownloadTaskKind, StageKind, TaskState},
    modpacks::CatalogPack,
};

#[test]
fn confirming_a_catalog_version_admits_a_download_before_fetching_the_archive() {
    let fixture = Fixture::new(game_ready);
    let mut cancellation = ModpackCancellation::default();
    let (_sub, progress) = observe::<ModpackProgressEvent>(&fixture.events, cancellation.scope());
    let request = ModpackRequest::catalog(
        fixture.data.clone().into(),
        CatalogPack {
            provider: Provider::CurseForge,
            project_id: "invalid project".into(),
            version_id: "1".into(),
            preselected: None,
        },
        true,
        "Direct Install".into(),
        options(),
        None,
    );
    let reply = fixture.client.submit(request, &mut cancellation);
    let (task, state) = progress
        .recv_timeout(DEADLINE)
        .map(|event| (event.payload().task, event.payload().pack))
        .unwrap();
    assert!(matches!(
        state,
        super::super::super::ModpackPackState::Planning
    ));
    let result = block_on(reply).unwrap();
    assert!(matches!(
        result.outcome(),
        ModpackTerminalOutcome::Failed { .. }
    ));
    let download = fixture
        .events
        .download_center()
        .snapshot()
        .1
        .into_iter()
        .find(|entry| Some(entry.id()) == task)
        .unwrap();
    assert_eq!(download.kind(), DownloadTaskKind::Modpack);
    assert_eq!(download.label(), "Direct Install");
    assert_eq!(download.state(), TaskState::Failed);
    assert_eq!(
        download.stages().first().unwrap().kind(),
        StageKind::PackArchive
    );
}
