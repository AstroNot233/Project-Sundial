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
            cx.new(|cx| Discover::new(None, lifecycle.events(), window, cx))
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
