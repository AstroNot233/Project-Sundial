// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::desktop::{
    content_catalog::Provider,
    downloads::{DownloadTaskKind, StageKind, TaskState},
};

#[test]
fn the_latest_pack_click_admits_a_download_before_resolving_a_release() {
    let fixture = Fixture::new(game_ready);
    let mut cancellation = ModpackCancellation::default();
    let (_sub, progress) = observe::<ModpackProgressEvent>(&fixture.events, cancellation.scope());
    let request = ModpackRequest::catalog_latest(
        fixture.data.clone().into(),
        Provider::CurseForge,
        "invalid project".into(),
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
