// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{Div, Element, Stateful, WindowOptions, kit};
use gpui::{TestAppContext, VisualTestContext};

use super::*;

#[test]
fn dependency_review_scopes_repeated_labels_to_their_groups_and_rows() {
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| DependencyGroups)
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| window.draw(cx).clear(cx));
    app.quit();
}

struct DependencyGroups;

impl Render for DependencyGroups {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex().children([
            group("content-cart.enable-group", cx),
            group("content-cart.satisfied-group", cx),
        ])
    }
}

fn group(key: &'static str, cx: &App) -> AnyElement {
    let rows = ["mods/first.jar", "mods/second.jar"].map(|path| row(path, cx));
    let mut group = section(key, rows.into_iter(), cx).unwrap();
    assert_eq!(element_id(&mut group), key.into());
    group
}

fn row(path: &'static str, cx: &App) -> AnyElement {
    let mut row = item_row(path, "Dependency", "Same visible detail", cx);
    assert_eq!(element_id(&mut row), path.into());
    row
}

fn element_id(element: &mut AnyElement) -> ElementId {
    let div = element.downcast_mut::<Stateful<Div>>().unwrap();
    Element::id(div).unwrap()
}
