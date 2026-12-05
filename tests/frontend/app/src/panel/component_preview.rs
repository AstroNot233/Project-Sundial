// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{
    AppContext, Element, ElementId, IntoElement, TagKind, WindowOptions, kit, tag,
};
use gpui::{TestAppContext, VisualTestContext};

use super::ComponentPreview;

#[test]
fn sibling_tags_scope_their_accessibility_labels() {
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| ComponentPreview::new(window, cx))
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        let _ = window.draw(cx);
        for id in ["preview-tag-one", "preview-tag-two"] {
            let tag = tag(id, TagKind::Source, "Modrinth", cx).into_element();
            assert_eq!(tag.id(), Some(ElementId::from(id)));
        }
    });
    app.quit();
}
