// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{AppContext, ElementId, Role, WindowOptions, accessibility_snapshots, kit};
use gpui::{TestAppContext, VisualTestContext};

use super::{ComponentPreview, tr};

#[test]
fn sibling_tags_expose_distinct_accessibility_values() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| ComponentPreview::new(window, cx))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        let elements = accessibility_snapshots(window);
        for (id, expected) in [
            (
                "preview-optimization",
                tr(cx, "component-preview.optimization"),
            ),
            ("preview-client", tr(cx, "component-preview.client")),
            ("preview-source", "Modrinth"),
            ("preview-snapshot", tr(cx, "component-preview.snapshot")),
            (
                "preview-april-fools",
                tr(cx, "component-preview.april-fools"),
            ),
            ("preview-count", "2"),
        ] {
            let tag_id = ElementId::from(id);
            let values: Vec<_> = elements
                .iter()
                .filter(|label| label.role() == Some(Role::Label) && label.path().contains(&tag_id))
                .map(|label| label.value())
                .collect();
            assert_eq!(values, [Some(expected)], "accessibility value of {id}");
        }
    });
    app.quit();
    Ok(())
}
