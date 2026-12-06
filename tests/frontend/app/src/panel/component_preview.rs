// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{
    Anchor, AppContext, Button, ConfirmationKind, Context, ElementId, IconName, IntoElement, Label,
    ParentElement, QuietMenu, QuietMenuItem, Render, Role, Styled, Window, WindowExt,
    WindowOptions, accessibility_snapshots, div, kit, open_quiet_confirmation, open_quiet_dialog,
    point, px, quiet_dropdown, quiet_popover,
};
use gpui::{
    Bounds, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext,
    WindowBounds, size,
};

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
            ("transfer", tr(cx, "component-preview.progress-transfer")),
            ("loading", tr(cx, "component-preview.progress-loading")),
            ("complete", tr(cx, "downloads.completed")),
            ("failed", tr(cx, "downloads.failed")),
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

#[test]
fn confirmation_requires_an_explicit_button_and_returns_focus() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let mut window = interaction_fixture(&app, Surface::Destructive)?;
    let trigger = focus_trigger(&mut window);

    press_key(&mut window, "enter");
    window.update(|window, cx| assert!(window.has_active_dialog(cx)));
    press_key(&mut window, "enter");
    press_key(&mut window, "escape");
    window.simulate_click(point(px(8.), px(100.)), gpui::Modifiers::default());
    window.update(|window, cx| assert!(window.has_active_dialog(cx)));

    press_key(&mut window, "tab");
    press_key(&mut window, "enter");
    window.update(|window, cx| {
        assert!(!window.has_active_dialog(cx));
        assert!(trigger.is_focused(window));
    });
    app.quit();
    Ok(())
}

#[test]
fn ordinary_dialog_and_popover_restore_focus_on_escape() -> gpui::Result<()> {
    for surface in [Surface::Dialog, Surface::Popover] {
        let app = TestAppContext::single();
        let mut window = interaction_fixture(&app, surface)?;
        let trigger = focus_trigger(&mut window);

        press_key(&mut window, "enter");
        window.update(|window, _| assert!(!trigger.is_focused(window)));
        press_key(&mut window, "escape");
        window.update(|window, cx| {
            assert!(!window.has_active_dialog(cx));
            assert!(trigger.is_focused(window));
        });
        app.quit();
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Surface {
    Destructive,
    Dialog,
    Popover,
}

impl Render for Surface {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let trigger = Button::new("fixture-trigger").label("Open");
        let control = match self {
            Self::Destructive => trigger
                .on_click(|_, window, cx| {
                    open_quiet_confirmation(
                        window,
                        cx,
                        ConfirmationKind::Destructive,
                        "Delete sample?",
                        "Confirmation fixture",
                        ("Cancel", "Delete"),
                        |_, _| panic!("only Cancel was selected"),
                    );
                })
                .into_any_element(),
            Self::Dialog => trigger
                .on_click(|_, window, cx| {
                    open_quiet_dialog(window, cx, |dialog, _, _| dialog.title("Fixture"));
                })
                .into_any_element(),
            Self::Popover => {
                quiet_popover("fixture-popover", trigger, false, cx, Label::new("Fixture"))
            }
        };
        div().child(control)
    }
}

fn interaction_fixture(app: &TestAppContext, surface: Surface) -> gpui::Result<VisualTestContext> {
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| surface))
    })?;
    let window = VisualTestContext::from_window(handle, app);
    window.run_until_parked();
    Ok(window)
}

fn focus_trigger(window: &mut VisualTestContext) -> gpui::FocusHandle {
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

#[test]
fn dropdown_menu_supports_keyboard_navigation_and_focus_restoration() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut window = dropdown_fixture(&app, false, log.clone())?;
    let trigger = focus_trigger(&mut window);

    press_key(&mut window, "enter");
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(!trigger.is_focused(window));
        assert!(has_role(window, Role::Menu));
    });

    press_key(&mut window, "down");
    assert_eq!(selected_item_label(&mut window).as_deref(), Some("First"));
    press_key(&mut window, "down");
    assert_eq!(selected_item_label(&mut window).as_deref(), Some("Second"));
    press_key(&mut window, "down");
    assert_eq!(selected_item_label(&mut window).as_deref(), Some("Danger"));
    press_key(&mut window, "up");
    assert_eq!(selected_item_label(&mut window).as_deref(), Some("Second"));
    press_key(&mut window, "end");
    assert_eq!(selected_item_label(&mut window).as_deref(), Some("Danger"));
    press_key(&mut window, "home");
    assert_eq!(selected_item_label(&mut window).as_deref(), Some("First"));

    press_key(&mut window, "enter");
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(!has_role(window, Role::Menu));
        assert!(trigger.is_focused(window));
    });
    assert_eq!(log.borrow().as_slice(), ["first"]);
    app.quit();
    Ok(())
}

#[test]
fn dropdown_menu_escape_and_outside_click_dismiss_and_disabled_ignores_click() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut window = dropdown_fixture(&app, false, log.clone())?;
    let trigger = focus_trigger(&mut window);

    press_key(&mut window, "enter");
    press_key(&mut window, "escape");
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(!has_role(window, Role::Menu));
        assert!(trigger.is_focused(window));
    });

    press_key(&mut window, "enter");
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(has_role(window, Role::Menu));
    });
    window.simulate_click(point(px(360.), px(260.)), Modifiers::default());
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(!has_role(window, Role::Menu));
    });
    app.quit();

    let disabled_app = TestAppContext::single();
    let mut disabled_window = dropdown_fixture(&disabled_app, true, log)?;
    disabled_window.simulate_click(point(px(16.), px(16.)), Modifiers::default());
    disabled_window.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(!has_role(window, Role::Menu));
    });
    disabled_app.quit();
    Ok(())
}

struct DropdownFixture {
    disabled: bool,
    log: std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>,
}

impl Render for DropdownFixture {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let log = self.log.clone();
        let trigger = Button::new("fixture-menu-trigger").label("Actions");
        div().child(quiet_dropdown(
            trigger,
            Anchor::TopLeft,
            self.disabled,
            move |menu, _, _| {
                let first_log = log.clone();
                let second_log = log.clone();
                let disabled_log = log.clone();
                let danger_log = log.clone();
                menu.separator()
                    .section("Primary")
                    .item(
                        QuietMenuItem::new("First")
                            .id(ElementId::Name("item-first".into()))
                            .checked(true)
                            .on_click(move |_, _| first_log.borrow_mut().push("first")),
                    )
                    .item(
                        QuietMenuItem::new("Second")
                            .id(ElementId::Name("item-second".into()))
                            .checked(false)
                            .on_click(move |_, _| second_log.borrow_mut().push("second")),
                    )
                    .separator()
                    .separator()
                    .section("Danger Zone")
                    .item(
                        QuietMenuItem::new("Disabled")
                            .id(ElementId::Name("item-disabled".into()))
                            .disabled(true)
                            .on_click(move |_, _| disabled_log.borrow_mut().push("disabled")),
                    )
                    .item(
                        QuietMenuItem::new("Danger")
                            .id(ElementId::Name("item-danger".into()))
                            .icon(IconName::Delete)
                            .danger(true)
                            .on_click(move |_, _| danger_log.borrow_mut().push("danger")),
                    )
                    .separator()
            },
        ))
    }
}

fn dropdown_fixture(
    app: &TestAppContext,
    disabled: bool,
    log: std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>,
) -> gpui::Result<VisualTestContext> {
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| DropdownFixture { disabled, log })
        })
    })?;
    let window = VisualTestContext::from_window(handle, app);
    window.run_until_parked();
    Ok(window)
}

fn has_role(window: &Window, role: Role) -> bool {
    accessibility_snapshots(window)
        .iter()
        .any(|snapshot| snapshot.role() == Some(role) && snapshot.visible())
}

fn selected_item_label(window: &mut VisualTestContext) -> Option<String> {
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        accessibility_snapshots(window)
            .into_iter()
            .find(|snapshot| {
                snapshot.role() == Some(Role::MenuItem) && snapshot.selected() == Some(true)
            })
            .and_then(|snapshot| snapshot.label().map(str::to_owned))
    })
}

struct BottomTriggerFixture;

impl Render for BottomTriggerFixture {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let menu = quiet_dropdown(
            Button::new("bottom-trigger").label("Switch Instance"),
            Anchor::TopLeft,
            false,
            build_bottom_menu,
        );
        div()
            .size_full()
            .relative()
            .child(div().absolute().top(px(340.)).left(px(40.)).child(menu))
    }
}

fn build_bottom_menu(
    menu: QuietMenu,
    window: &mut Window,
    cx: &mut Context<'_, QuietMenu>,
) -> QuietMenu {
    ["Alpha", "Beta", "Gamma", "Delta"]
        .into_iter()
        .fold(menu.searchable("Search", window, cx), |menu, label| {
            menu.item(QuietMenuItem::new(label).on_click(|_, _| {}))
        })
}

#[test]
fn dropdown_flips_above_trigger_without_covering_it_near_window_bottom() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        kit::init(cx);
        let bounds = WindowBounds::Windowed(Bounds::centered(None, size(px(600.), px(400.)), cx));
        kit::open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| BottomTriggerFixture),
        )
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.run_until_parked();
    focus_trigger(&mut window);
    press_key(&mut window, "enter");

    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let snapshots = accessibility_snapshots(window);
        let bounds = |role| {
            snapshots
                .iter()
                .find(|s| s.role() == Some(role) && s.visible())
                .unwrap()
                .bounds()
        };
        let (trigger, menu) = (bounds(Role::Button), bounds(Role::Menu));
        assert!(menu.bottom() <= trigger.top() && menu.top() >= px(0.));
    });
    app.quit();
    Ok(())
}
