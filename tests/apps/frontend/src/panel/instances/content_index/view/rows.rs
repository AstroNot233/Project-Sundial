// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[cfg(debug_assertions)]
use super::*;

#[cfg(debug_assertions)]
#[test]
fn the_project_name_has_visible_space_beside_the_icon_and_opens_discover() {
    use std::cell::RefCell;

    use axlauncher_ui::{WindowOptions, kit, px, size};
    use gpui::{Modifiers, Render, TestAppContext, VisualTestContext};

    struct ProjectRow(Rc<RowHandler>);

    impl Render for ProjectRow {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<'_, Self>) -> impl IntoElement {
            let project = ProjectRef::new(Platform::Modrinth, "abcd1234");
            h_flex().w_40().child(project_cell(
                Some(Path::new("project.png")),
                Some(&project),
                "mods/example.jar",
                "Fabulously Optimized".into(),
                1.,
                &self.0,
            ))
        }
    }

    let opened = Rc::new(RefCell::new(None));
    let result = opened.clone();
    let action: Rc<RowHandler> = Rc::new(move |action, _, _| {
        if let RowAction::Open(project) = action {
            result.replace(Some(project));
        }
    });
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| ProjectRow(action))
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.simulate_resize(size(px(720.), px(560.)));
    window.update(|window, cx| {
        let _ = window.draw(cx);
        if let Some(tree) = window.debug_a11y_tree_json() {
            let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
            let nodes = tree["nodes"].as_object().unwrap();
            assert!(
                nodes
                    .values()
                    .any(|node| node["aria"]["label"] == "Fabulously Optimized")
            );
        }
    });
    let icon = window
        .debug_bounds("content-index-project-icon:mods/example.jar")
        .unwrap();
    let name = window
        .debug_bounds("content-index-project-name:mods/example.jar")
        .unwrap();
    assert!(name.left() >= icon.right());
    assert!(name.size.width > icon.size.width * 2.);
    window.simulate_click(name.center(), Modifiers::default());
    assert_eq!(
        *opened.borrow(),
        Some(ProjectRef::new(Platform::Modrinth, "abcd1234"))
    );
    app.quit();
}
