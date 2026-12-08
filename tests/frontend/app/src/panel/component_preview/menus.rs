// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;
use std::rc::Rc;

use axlauncher_ui::{
    Anchor, AppContext, Button, Context, ElementId, Entity, IconName, IndexPath, IntoElement,
    Modifiers, Palette, ParentElement, QuietFilterItem, QuietFilterMenu, QuietMenuItem, Render,
    Role, SearchableVec, Select, SelectEvent, SelectState, Styled, Window, WindowOptions,
    accessibility_snapshots, div, kit, point, px, quiet_dropdown, quiet_filter_dropdown,
};
use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};

#[test]
fn quiet_select_supports_keyboard_confirm_and_dismiss() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let confirmed = Rc::new(RefCell::new(Vec::new()));
    let (handle, fixture) = app.update(|cx| {
        Palette::Dark.install(cx);
        let confirmed = confirmed.clone();
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| SelectFixture::new(false, confirmed, window, cx))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.run_until_parked();
    let trigger = focus_first(&mut window);

    press_key(&mut window, "enter");
    assert!(has_visible_role(&mut window, Role::Menu));
    press_key(&mut window, "down");
    press_key(&mut window, "enter");
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(!has_role(window, Role::Menu));
        assert!(trigger.is_focused(window));
        assert_eq!(
            fixture.read(cx).select.read(cx).selected_value(),
            Some(&"Fabric")
        );
    });
    assert_eq!(confirmed.borrow().as_slice(), ["Fabric"]);

    press_key(&mut window, "down");
    assert!(has_visible_role(&mut window, Role::Menu));
    press_key(&mut window, "escape");
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(!has_role(window, Role::Menu));
        assert!(trigger.is_focused(window));
    });

    press_key(&mut window, "enter");
    assert!(has_visible_role(&mut window, Role::Menu));
    window.simulate_click(point(px(380.), px(280.)), Modifiers::default());
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(!has_role(window, Role::Menu));
    });
    app.quit();
    Ok(())
}

#[test]
fn searchable_quiet_select_filters_items_and_keeps_spaces() -> gpui::Result<()> {
    let search_app = TestAppContext::single();
    let search_log = Rc::new(RefCell::new(Vec::new()));
    let (handle, search_fixture) = search_app.update(|cx| {
        Palette::Light.install(cx);
        let search_log = search_log.clone();
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| SelectFixture::new(true, search_log, window, cx))
        })
    })?;
    let mut search_win = VisualTestContext::from_window(handle, &search_app);
    search_win.run_until_parked();
    focus_first(&mut search_win);
    press_key(&mut search_win, "enter");
    assert!(has_visible_role(&mut search_win, Role::Menu));
    search_win.simulate_keystrokes("f a b space i t e m");
    search_win.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(has_role(window, Role::Menu));
        assert_eq!(menu_item_labels(window), ["Fab Item"]);
    });
    press_key(&mut search_win, "enter");
    search_win.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert_eq!(
            search_fixture.read(cx).select.read(cx).selected_value(),
            Some(&"Fab Item")
        );
    });
    assert_eq!(search_log.borrow().as_slice(), ["Fab Item"]);
    search_app.quit();
    Ok(())
}

#[test]
fn quiet_filter_menu_updates_draft_clears_applies_and_restores_focus() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let applied = Rc::new(RefCell::new(Vec::new()));
    let (handle, _) = app.update(|cx| {
        Palette::Dark.install(cx);
        let applied = applied.clone();
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| FilterFixture { applied })
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.run_until_parked();
    let trigger = focus_first(&mut window);

    press_key(&mut window, "enter");
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(!trigger.is_focused(window));
    });
    assert_filter_pair(&mut window, [true, false]);

    click_id(&mut window, "filter-opt-1");
    assert_filter_pair(&mut window, [true, true]);

    click_id(&mut window, "quiet-filter-clear");
    assert_filter_pair(&mut window, [false, false]);

    click_id(&mut window, "filter-opt-0");
    click_id(&mut window, "quiet-filter-apply");
    assert_filter_closed(&mut window, &trigger);
    assert_eq!(applied.borrow().as_slice(), [[true, false]]);

    press_key(&mut window, "enter");
    assert_filter_pair(&mut window, [true, false]);
    press_key(&mut window, "escape");
    assert_filter_closed(&mut window, &trigger);
    app.quit();
    Ok(())
}

#[test]
fn searchable_quiet_menu_filters_rows_and_keeps_pinned_footer() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let picked = Rc::new(RefCell::new(Vec::new()));
    let (handle, _) = app.update(|cx| {
        Palette::Dark.install(cx);
        let picked = picked.clone();
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| InstancePickerFixture { picked })
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.run_until_parked();
    focus_first(&mut window);

    press_key(&mut window, "enter");
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert_eq!(
            menu_item_labels(window),
            ["Fabric Survival", "Create Modpack", "New Instance"]
        );
    });

    window.simulate_keystrokes("c r e a t e");
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert_eq!(menu_item_labels(window), ["Create Modpack", "New Instance"]);
    });

    click_id(&mut window, "picker-item-1");
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(!has_role(window, Role::Menu));
    });
    assert_eq!(picked.borrow().as_slice(), ["create"]);
    app.quit();
    Ok(())
}

struct SelectFixture {
    select: Entity<SelectState<SearchableVec<&'static str>>>,
}

impl SelectFixture {
    fn new(
        searchable: bool,
        confirmed: Rc<RefCell<Vec<&'static str>>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let items = if searchable {
            vec!["Vanilla", "Fab Item", "NeoForge"]
        } else {
            vec!["Vanilla", "Fabric", "NeoForge"]
        };
        let select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(items),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
            .searchable(searchable)
        });
        cx.subscribe_in(
            &select,
            window,
            move |_, _, event: &SelectEvent<_>, _, _| {
                record_confirm(&confirmed, event);
            },
        )
        .detach();
        Self { select }
    }
}

fn record_confirm<D>(log: &RefCell<Vec<&'static str>>, event: &SelectEvent<D>)
where
    D: axlauncher_ui::SelectDelegate + 'static,
    D::Item: axlauncher_ui::SelectItem<Value = &'static str>,
{
    if let SelectEvent::Confirm(Some(value)) = event {
        log.borrow_mut().push(*value);
    }
}

impl Render for SelectFixture {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .w_48()
            .child(Select::new(&self.select).id("test-select"))
    }
}

struct FilterFixture {
    applied: Rc<RefCell<Vec<Vec<bool>>>>,
}

impl Render for FilterFixture {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let applied = self.applied.clone();
        let trigger = Button::new("filter-fixture-trigger").label("Filter");
        let apply_label = |n| format!("Apply ({n})").into();
        div().child(quiet_filter_dropdown(
            trigger,
            Anchor::TopLeft,
            false,
            move |_, _| {
                let applied = applied.clone();
                QuietFilterMenu::new("Category", "Clear", "Reset", apply_label)
                    .item(
                        QuietFilterItem::new("Optimization")
                            .id("filter-opt-0")
                            .checked(true),
                    )
                    .item(
                        QuietFilterItem::new("Shaders")
                            .id("filter-opt-1")
                            .checked(false),
                    )
                    .on_apply(move |next, _, _| applied.borrow_mut().push(next.to_vec()))
            },
        ))
    }
}

struct InstancePickerFixture {
    picked: Rc<RefCell<Vec<&'static str>>>,
}

impl Render for InstancePickerFixture {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let picked = self.picked.clone();
        let trigger = Button::new("picker-fixture-trigger").label("Switch");
        div().child(quiet_dropdown(
            trigger,
            Anchor::TopLeft,
            false,
            move |menu, window, cx| {
                let log_one = picked.clone();
                let log_two = picked.clone();
                menu.searchable("Search instances", window, cx)
                    .item(
                        QuietMenuItem::new("Fabric Survival")
                            .id("picker-item-0")
                            .icon(IconName::LayoutDashboard)
                            .subtitle("Fabric · 1.21.6")
                            .on_click(move |_, _| log_one.borrow_mut().push("fabric")),
                    )
                    .item(
                        QuietMenuItem::new("Create Modpack")
                            .id("picker-item-1")
                            .icon(IconName::Settings2)
                            .subtitle("NeoForge · 1.21.1")
                            .on_click(move |_, _| log_two.borrow_mut().push("create")),
                    )
                    .separator()
                    .item(
                        QuietMenuItem::new("New Instance")
                            .id("picker-new")
                            .icon(IconName::Plus)
                            .pinned(true),
                    )
            },
        ))
    }
}

fn focus_first(window: &mut VisualTestContext) -> gpui::FocusHandle {
    window.update(|window, cx| {
        window.focus_next(cx);
        window.draw(cx).clear(cx);
        window.focused(cx).unwrap()
    })
}

fn press_key(window: &mut VisualTestContext, key: &str) {
    let keystroke =
        window.update(|_, cx| Keystroke::parse_with_os(key, cx.platform_info().os).unwrap());
    window.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    window.simulate_event(KeyUpEvent { keystroke });
}

fn click_id(window: &mut VisualTestContext, id: &'static str) {
    let bounds = window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let target = ElementId::from(id);
        accessibility_snapshots(window)
            .into_iter()
            .find(|snapshot| snapshot.path().last() == Some(&target))
            .map(|snapshot| snapshot.bounds())
            .unwrap_or_else(|| panic!("missing snapshot for {id}"))
    });
    window.simulate_click(bounds.center(), Modifiers::default());
}

fn has_role(window: &Window, role: Role) -> bool {
    accessibility_snapshots(window)
        .iter()
        .any(|snapshot| snapshot.role() == Some(role) && snapshot.visible())
}

fn has_visible_role(window: &mut VisualTestContext, role: Role) -> bool {
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        has_role(window, role)
    })
}

fn menu_item_labels(window: &Window) -> Vec<String> {
    let mut items: Vec<_> = accessibility_snapshots(window)
        .into_iter()
        .filter(|snapshot| snapshot.role() == Some(Role::MenuItem))
        .filter_map(|snapshot| {
            snapshot
                .label()
                .map(|label| (snapshot.bounds().origin.y, label.to_owned()))
        })
        .collect();
    items.sort_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    items.into_iter().map(|(_, label)| label).collect()
}

fn assert_filter_pair(window: &mut VisualTestContext, expected: [bool; 2]) {
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert_eq!(checkbox_state(window, "filter-opt-0"), Some(expected[0]));
        assert_eq!(checkbox_state(window, "filter-opt-1"), Some(expected[1]));
    });
}

fn assert_filter_closed(window: &mut VisualTestContext, trigger: &gpui::FocusHandle) {
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let open = accessibility_snapshots(window)
            .into_iter()
            .any(|snapshot| snapshot.role() == Some(Role::CheckBox));
        assert!(!open);
        assert!(trigger.is_focused(window));
    });
}

fn checkbox_state(window: &Window, id: &'static str) -> Option<bool> {
    let target = ElementId::from(id);
    accessibility_snapshots(window)
        .into_iter()
        .find(|snapshot| snapshot.path().last() == Some(&target))
        .and_then(|snapshot| snapshot.checked())
}
