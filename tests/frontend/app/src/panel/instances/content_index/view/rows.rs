// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[cfg(debug_assertions)]
use super::*;

#[cfg(debug_assertions)]
fn local_mod(path: &str, enabled: bool) -> ContentEntry {
    ContentEntry::local(
        path,
        ResourceKind::Mod,
        3,
        None,
        enabled,
        UpdateState::Unchecked,
    )
}

#[cfg(debug_assertions)]
struct OwnedRows;

#[cfg(debug_assertions)]
impl gpui::Render for OwnedRows {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<'_, Self>,
    ) -> impl IntoElement {
        let selected = Selection::default();
        let action: Rc<RowHandler> = Rc::new(|_, _, _| ());
        let entries = [
            ("mods/pack.jar", PackOwnership::Pack),
            ("mods/changed.jar", PackOwnership::Modified),
            ("mods/user.jar", PackOwnership::User),
        ];
        let render = |(index, (path, pack))| {
            let mut entry = local_mod(path, true);
            entry.pack = pack;
            row(
                &entry,
                RowContext {
                    index,
                    selected: &selected,
                    busy: false,
                    action: &action,
                },
                window,
                cx,
            )
        };
        let rows = entries
            .into_iter()
            .enumerate()
            .map(render)
            .collect::<Vec<_>>();
        axlauncher_ui::v_flex().children(rows)
    }
}

#[cfg(debug_assertions)]
#[test]
fn only_pack_owned_rows_render_the_lock_indicator() {
    use axlauncher_ui::{WindowOptions, kit};
    use gpui::{TestAppContext, VisualTestContext};

    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| OwnedRows)).unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window
            .debug_bounds("content-locked:mods/pack.jar")
            .is_some()
    );
    assert!(
        window
            .debug_bounds("content-locked:mods/changed.jar")
            .is_some()
    );
    assert!(
        window
            .debug_bounds("content-locked:mods/user.jar")
            .is_none()
    );
    app.quit();
}

#[cfg(debug_assertions)]
#[test]
fn row_actions_request_the_opposite_enabled_state() {
    use std::cell::RefCell;

    use axlauncher_ui::{WindowOptions, kit};
    use gpui::{Context, Modifiers, Render, TestAppContext, VisualTestContext};

    struct ToggleRows(Rc<RowHandler>);

    impl Render for ToggleRows {
        fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
            let on = local_mod("mods/on.jar", true);
            let off = local_mod("mods/off.jar.disabled", false);
            h_flex()
                .gap_6()
                .child(row_menu(&on, false, self.0.clone(), cx))
                .child(row_menu(&off, false, self.0.clone(), cx))
        }
    }

    let requests = Rc::new(RefCell::new(Vec::new()));
    let captured = requests.clone();
    let action: Rc<RowHandler> = Rc::new(move |action, _, _| {
        if let RowAction::SetEnabled(path, enabled) = action {
            captured.borrow_mut().push((path, enabled));
        }
    });
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| ToggleRows(action))
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    let _ = window.update(|window, cx| window.draw(cx));
    for (selector, path, enabled) in [
        ("content-index-row-menu:mods/on.jar", "mods/on.jar", false),
        (
            "content-index-row-menu:mods/off.jar.disabled",
            "mods/off.jar.disabled",
            true,
        ),
    ] {
        let trigger = window.debug_bounds(selector).unwrap();
        window.simulate_click(trigger.center(), Modifiers::default());
        let _ = window.update(|window, cx| window.draw(cx));
        window.simulate_keystrokes("down enter");
        let _ = window.update(|window, cx| window.draw(cx));
        assert_eq!(
            requests.borrow_mut().pop(),
            Some((path.to_owned(), enabled))
        );
    }
    app.quit();
}

#[cfg(debug_assertions)]
#[test]
fn a_world_data_pack_shows_its_type_and_reveals_its_file() {
    use std::cell::RefCell;

    use axlauncher_ui::{WindowOptions, kit};
    use gpui::{Context, Modifiers, Render, TestAppContext, VisualTestContext};

    const PACK: &str = "saves/First World/datapacks/example.zip";

    struct DataPackRow(Rc<RowHandler>);

    impl Render for DataPackRow {
        fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
            let entry = ContentEntry::local(
                PACK,
                ResourceKind::DataPack,
                3,
                None,
                true,
                UpdateState::NotApplicable,
            );
            let selected = Selection::default();
            let context = RowContext {
                index: 0,
                selected: &selected,
                busy: false,
                action: &self.0,
            };
            row(&entry, context, window, cx)
        }
    }

    let revealed = Rc::new(RefCell::new(None));
    let captured = revealed.clone();
    let action: Rc<RowHandler> = Rc::new(move |action, _, _| {
        if let RowAction::Reveal(path) = action {
            captured.replace(Some(path));
        }
    });
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        crate::i18n::set_language(
            axlauncher_core::desktop::settings::LauncherLanguage::English,
            cx,
        );
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| DataPackRow(action))
        })
        .unwrap()
    });
    let mut window = VisualTestContext::from_window(handle, &app);
    let _ = window.update(|window, cx| window.draw(cx));
    assert!(
        window
            .debug_bounds("content-index-cell:Data pack")
            .is_some()
    );
    let trigger = window
        .debug_bounds("content-index-row-menu:saves/First World/datapacks/example.zip")
        .unwrap();
    window.simulate_click(trigger.center(), Modifiers::default());
    let _ = window.update(|window, cx| window.draw(cx));
    window.simulate_keystrokes("down enter");
    assert_eq!(revealed.borrow().as_deref(), Some(PACK));
    app.quit();
}

#[cfg(debug_assertions)]
struct ProjectRow(Rc<RowHandler>);

#[cfg(debug_assertions)]
impl gpui::Render for ProjectRow {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<'_, Self>) -> impl IntoElement {
        let project = ProjectRef::new(Platform::Modrinth, "abcd1234");
        let title = open_project_button(
            project,
            "mods/example.jar",
            "Fabulously Optimized".into(),
            self.0.clone(),
        );
        list_row("project-row", KIND, 0, false, cx)
            .child(project_art(
                Some(Path::new("project.png")),
                "mods/example.jar",
                cx,
            ))
            .child(list_primary(KIND, h_flex().min_w_0().child(title)))
    }
}

#[cfg(debug_assertions)]
#[test]
fn the_project_name_has_visible_space_beside_the_icon_and_opens_discover() {
    use std::cell::RefCell;

    use axlauncher_ui::{WindowOptions, kit, px, size};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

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
