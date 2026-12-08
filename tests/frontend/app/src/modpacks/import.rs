// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{fs::File, io::Write, path::Path};

use axlauncher_core::desktop::{
    bootstrap::modpack_client, events::DesktopLifecycle, settings::LauncherLanguage,
};
use axlauncher_ui::{ElementId, Palette, WindowOptions, accessibility_snapshots, kit};
use futures::executor::block_on;
use gpui::{Render, TestAppContext, VisualTestContext};

use super::*;
use crate::test_zip as zip;
use axlauncher_core::desktop::instance_model::InstanceRoot;

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
    }
}

#[test]
fn local_import_suggests_a_free_folder_and_shows_the_quiet_dialog() {
    let lifecycle = DesktopLifecycle::start().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().join("local.mrpack");
    write_fixture(&path);
    let pack = block_on(modpack_client(&lifecycle.events()).inspect(path)).unwrap();
    let app = TestAppContext::single();
    let handle = app.update(|cx| {
        Palette::Dark.install(cx);
        crate::i18n::set_language(LauncherLanguage::English, cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Empty))
            .unwrap()
            .0
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| show_fixture(pack, window, cx));
    window.run_until_parked();
    window.update(assert_controls);
    app.quit();
}

fn show_fixture(pack: ModpackInspectView, window: &mut Window, cx: &mut App) {
    let taken = vec![(
        InstanceRoot::Workspace,
        BTreeSet::from(["local pack".into()]),
    )];
    let form = cx.new(|cx| ImportForm::new(pack.clone(), Vec::new(), taken.clone(), window, cx));
    assert_eq!(form.read(cx).folder(cx).unwrap(), "Local Pack (2)");
    assert!(form.read(cx).automatic);
    open_import(pack, Vec::new(), taken, Rc::new(|_, _, _| ()), window, cx);
}

fn assert_controls(window: &mut Window, cx: &mut App) {
    window.draw(cx).clear(cx);
    let snapshots = accessibility_snapshots(window);
    let install = ElementId::from("modpack-import-install");
    assert!(
        snapshots
            .iter()
            .any(|snapshot| snapshot.path().contains(&install)
                && snapshot.label() == Some(tr(cx, "modpacks.install"))
                && snapshot.disabled() != Some(true))
    );
    let unavailable = [
        ElementId::from("modpack-import-destination"),
        ElementId::from("modpack-import-restricted"),
    ];
    assert!(
        snapshots
            .iter()
            .all(|snapshot| !unavailable.iter().any(|id| snapshot.path().contains(id)))
    );
}

fn write_fixture(path: &Path) {
    let mut archive = zip::ZipWriter::new(File::create(path).unwrap());
    archive
        .start_file(
            "modrinth.index.json",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
    archive.write_all(br#"{"formatVersion":1,"game":"minecraft","name":"Local Pack","versionId":"1","dependencies":{"minecraft":"1.21.1"},"files":[]}"#).unwrap();
    archive.finish().unwrap();
}
