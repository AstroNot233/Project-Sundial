// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::downloads::{DownloadTaskKind, StageKind};
use axlauncher_core::desktop::events::DesktopLifecycle;
use axlauncher_core::desktop::installation::InstallPurpose;
use axlauncher_ui::{Element, ElementId, IntoElement};
use gpui::TestAppContext;

use super::render_stage;

#[test]
fn stage_rows_scope_the_repeated_accessibility_labels() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let center = lifecycle.events().download_center();
    let kinds = [
        StageKind::GameMetadata,
        StageKind::GameFiles,
        StageKind::JavaRuntime,
    ];
    let task = center
        .begin(
            DownloadTaskKind::Install {
                purpose: InstallPurpose::Profile,
            },
            "Minecraft",
            &kinds,
        )
        .unwrap();
    let first = task.stages().stage(StageKind::GameFiles);
    first.start();
    first.set_expected(12, 120);
    let tasks = center.snapshot().1;
    let stages = tasks.first().unwrap().stages();

    let app = TestAppContext::single();
    app.update(|cx| {
        axlauncher_ui::kit::init(cx);
        let ids: Vec<_> = stages
            .iter()
            .map(|&stage| render_stage(stage, cx).into_element().id())
            .collect();
        let expected =
            kinds.map(|kind| Some(ElementId::named_usize("download-stage", kind as usize)));
        assert_eq!(ids, expected);
    });
    app.quit();
}
