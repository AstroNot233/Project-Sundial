// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::{content_catalog::Provider, events::DesktopLifecycle};
use axlauncher_ui::{IntoElement, Render, WindowOptions, accessibility_snapshots, kit};
use gpui::{TestAppContext, VisualTestContext};

use super::*;

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
    }
}

#[test]
fn the_bbsmc_download_dialog_renders_the_shared_version_picker() {
    let app = TestAppContext::single();
    let lifecycle = DesktopLifecycle::start().unwrap();
    let handle = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Empty))
            .unwrap()
            .0
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        let project = CatalogProject {
            alternatives: None,
            provider: Provider::BbsMc,
            project_id: "fixture".into(),
            name: "Test Pack".into(),
            preferred: None,
        };
        let versions = cx.new(|_| CatalogVersions::new(&project, None, lifecycle.events()));
        show_download_links(project.name, versions, window, cx);
        window.draw(cx).clear(cx);
        let trigger = ElementId::from("modpack-install-version");
        assert!(
            accessibility_snapshots(window)
                .iter()
                .any(|item| item.path().contains(&trigger) && item.disabled() == Some(true))
        );
    });
    app.quit();
}
