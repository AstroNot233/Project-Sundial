// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{Element, RenderOnce, WindowOptions, kit};
use gpui::{TestAppContext, VisualTestContext};

use super::*;
use axlauncher_core::desktop::events::DesktopLifecycle;

#[test]
fn separate_metadata_labels_have_distinct_accessibility_ids() {
    let app = TestAppContext::single();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            super::super::tests::test_discover(lifecycle.events(), window, cx)
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        let identity = muted("modrinth · sodium", cx)
            .render(window, cx)
            .into_element()
            .id();
        let summary = muted("Rendering optimization", cx)
            .render(window, cx)
            .into_element()
            .id();
        assert!(identity.is_some() && summary.is_some());
        assert_ne!(identity, summary);

        assert_ne!(file_id("client.jar", 0), file_id("server.jar", 0));
        assert_ne!(file_id("client.jar", 0), file_id("client.jar", 1));
    });
    app.quit();
}

#[test]
fn empty_modpack_panel_disables_its_actions_in_both_themes_and_languages() {
    use axlauncher_core::desktop::{content_catalog::ProjectKind, settings::LauncherLanguage};
    use axlauncher_ui::{Palette, accessibility_snapshots};

    let lifecycle = DesktopLifecycle::start().unwrap();
    let app = TestAppContext::single();
    let (handle, discover) = app.update(|cx| {
        kit::init(cx);
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            super::super::tests::test_discover(lifecycle.events(), window, cx)
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| enable_modpack_panel(&discover, window, cx));
    let modes = [
        (Palette::Dark, LauncherLanguage::English),
        (Palette::Light, LauncherLanguage::SimplifiedChinese),
    ];
    for (palette, language) in modes {
        window.update(|window, cx| {
            palette.install(cx);
            crate::i18n::set_language(language, cx);
            window.draw(cx).clear(cx);
            let snapshots = accessibility_snapshots(window);
            assert_empty_controls(&snapshots, cx);
        });
    }
    app.quit();

    fn enable_modpack_panel(
        discover: &axlauncher_ui::Entity<Discover>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let picker = discover.read(cx).kind_picker.clone();
        picker.update(cx, |picker, cx| {
            picker.set_selected_value(&Some(ProjectKind::Modpack), window, cx)
        });
    }

    fn assert_empty_controls(snapshots: &[kit::base::test_support::ElementSnapshot], cx: &App) {
        let controls = [
            ("modpack-panel-install", "modpacks.install"),
            ("modpack-panel-clear", "modpack-panel.clear"),
            ("modpack-panel-version", "modpack-panel.version-none"),
        ];
        for (id, key) in controls {
            let id = ElementId::from(id);
            let state = snapshots
                .iter()
                .find(|snapshot| snapshot.path().contains(&id) && snapshot.disabled() == Some(true))
                .unwrap();
            assert_eq!(state.label(), Some(tr(cx, key)));
        }
        let destination = ElementId::from("modpack-panel-destination");
        assert!(
            !snapshots
                .iter()
                .any(|snapshot| snapshot.path().contains(&destination))
        );
    }
}
