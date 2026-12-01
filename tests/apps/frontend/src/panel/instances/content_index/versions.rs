// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[cfg(debug_assertions)]
use super::*;

#[cfg(debug_assertions)]
#[test]
fn version_rows_with_repeated_labels_render_as_distinct_choices() {
    use axlauncher_core::desktop::content::Platform;
    use axlauncher_ui::{WindowOptions, kit};
    use gpui::{TestAppContext, VisualTestContext};

    struct VersionRows;

    impl Render for VersionRows {
        fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
            v_flex().children(["one", "two"].map(|id| fixture_row(id, cx)))
        }
    }

    fn fixture_row(id: &str, cx: &App) -> impl IntoElement + use<> {
        version_row(
            &VersionRef::new(Platform::Modrinth, id),
            "1.0.0",
            (
                vec!["Manual download only".into()],
                Some("Missing one mod".into()),
            ),
            false,
            Rc::new(|_, _, _| {}),
            cx,
        )
    }

    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| VersionRows)
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        let _ = window.draw(cx);
        if let Some(tree) = window.debug_a11y_tree_json() {
            let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
            let nodes = tree["nodes"].as_object().unwrap();
            assert_eq!(
                nodes
                    .values()
                    .filter(|node| node["aria"]["value"] == "1.0.0")
                    .count(),
                2
            );
        }
    });
    let first = window
        .debug_bounds("content-index-version:modrinth:one")
        .unwrap();
    let second = window
        .debug_bounds("content-index-version:modrinth:two")
        .unwrap();
    assert!(first.bottom() <= second.top());
    app.quit();
}
