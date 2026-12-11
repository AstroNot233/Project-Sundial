// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{Element, RenderOnce, WindowOptions, kit};
use gpui::{TestAppContext, VisualTestContext};

use super::*;
use axlauncher_core::desktop::content_catalog::SkipReason;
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
        let failed = Discover::source_notice(
            Provider::Modrinth,
            &SourceStatus::Failed("Offline.".into()),
            cx,
        )
        .unwrap()
        .render(window, cx)
        .into_element()
        .id();
        let skipped = Discover::source_notice(
            Provider::CurseForge,
            &SourceStatus::Skipped(SkipReason::MissingApiKey),
            cx,
        )
        .unwrap()
        .render(window, cx)
        .into_element()
        .id();
        assert_eq!(
            failed,
            Some(ElementId::from((
                ElementId::from("discover-source-notice"),
                "Modrinth"
            )))
        );
        assert_eq!(
            skipped,
            Some(ElementId::from((
                ElementId::from("discover-source-notice"),
                "CurseForge"
            )))
        );
        assert!(Discover::source_notice(Provider::BbsMc, &SourceStatus::Ok, cx).is_none());
    });
    app.quit();
}

#[test]
fn browsing_modpacks_hides_the_cart_in_both_themes_and_languages() {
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
    window.update(|window, cx| {
        assert_cart(window, cx, false);
        let picker = discover.read(cx).kind_picker.clone();
        picker.update(cx, |picker, cx| {
            picker.set_selected_value(&ProjectKind::Mod, window, cx)
        });
        assert_cart(window, cx, true);
        picker.update(cx, |picker, cx| {
            picker.set_selected_value(&ProjectKind::Modpack, window, cx);
        });
    });
    let modes = [
        (Palette::Dark, LauncherLanguage::English),
        (Palette::Light, LauncherLanguage::SimplifiedChinese),
    ];
    for (palette, language) in modes {
        window.update(|window, cx| {
            palette.install(cx);
            crate::i18n::set_language(language, cx);
            assert_cart(window, cx, false);
        });
    }
    app.quit();

    fn assert_cart(window: &mut Window, cx: &mut App, visible: bool) {
        window.draw(cx).clear(cx);
        let cart = ElementId::from("content-cart-review-pending");
        let old_pack_cart = ElementId::from("modpack-panel-install");
        let snapshots = accessibility_snapshots(window);
        assert_eq!(
            snapshots.iter().any(|entry| entry.path().contains(&cart)),
            visible
        );
        assert!(
            !snapshots
                .iter()
                .any(|entry| entry.path().contains(&old_pack_cart))
        );
    }
}
