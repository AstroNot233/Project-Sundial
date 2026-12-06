// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{cell::RefCell, rc::Rc};

use axlauncher_ui::{
    AppContext, Context, IconName, IntoElement, Palette, ParentElement, QuietTabs, Render, Role,
    Styled, Window, WindowOptions, accessibility_snapshots, div, kit,
};
use gpui::{TestAppContext, VisualTestContext};

struct TabsFixture {
    folder: bool,
    selected: usize,
    changes: Rc<RefCell<Vec<usize>>>,
}

impl Render for TabsFixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let tabs = if self.folder {
            QuietTabs::folder("fixture-tabs")
        } else {
            QuietTabs::segmented("fixture-tabs")
        };
        let changes = self.changes.clone();
        let entity = cx.entity();
        div().size_full().child(
            ["Details", "Grid", "Gallery"]
                .into_iter()
                .fold(tabs, |tabs, label| {
                    tabs.tab(Some(IconName::FileText.into()), label)
                })
                .selected_index(self.selected)
                .on_change(move |index, _, cx| {
                    changes.borrow_mut().push(*index);
                    entity.update(cx, |fixture, cx| fixture.select(*index, cx));
                }),
        )
    }
}

/// A full key press: GPUI activates a focused element on release.
impl TabsFixture {
    fn select(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.selected = index;
        cx.notify();
    }
}

fn fixture(folder: bool, changes: Rc<RefCell<Vec<usize>>>) -> TabsFixture {
    TabsFixture {
        folder,
        selected: 0,
        changes,
    }
}

fn press(window: &mut VisualTestContext, key: &'static str) {
    window.simulate_keystrokes(key);
    window.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse(key).expect("a valid keystroke"),
    });
    window.update(|window, cx| window.draw(cx).clear(cx));
}

#[test]
fn quiet_tabs_rove_with_arrows_and_activate_with_enter() -> gpui::Result<()> {
    for folder in [false, true] {
        verify_keyboard(folder)?;
    }
    Ok(())
}

fn verify_keyboard(folder: bool) -> gpui::Result<()> {
    let app = TestAppContext::single();
    let changes = Rc::new(RefCell::new(Vec::new()));
    let opened = changes.clone();
    let (handle, fixture) = app.update(move |cx| {
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, move |_, cx| {
            cx.new(move |_| self::fixture(folder, opened))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    // The second frame applies the roving tab stop chosen by the first.
    window.update(|window, cx| window.draw(cx).clear(cx));
    window.update(|window, cx| window.draw(cx).clear(cx));
    window.update(|window, _| {
        let tabs = accessibility_snapshots(window)
            .into_iter()
            .filter(|node| node.role() == Some(Role::Tab))
            .count();
        assert_eq!(tabs, 3, "three tabs are exposed");
    });
    window.update(|window, cx| window.focus_next(cx));
    press(&mut window, "right");
    assert!(changes.borrow().is_empty(), "moving focus does not select");
    press(&mut window, "enter");
    assert_eq!(*changes.borrow(), [1]);
    press(&mut window, "end");
    press(&mut window, "space");
    assert_eq!(*changes.borrow(), [1, 2]);
    window.update(|_, cx| assert_eq!(fixture.read(cx).selected, 2));
    app.quit();
    Ok(())
}

struct LabeledButton;

impl Render for LabeledButton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        div().child(
            axlauncher_ui::primary_button("save", false, cx)
                .icon(IconName::Check)
                .label("Save"),
        )
    }
}

#[test]
fn a_redrawn_labeled_button_keeps_its_accessible_name() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| LabeledButton)
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        window.draw(cx).clear(cx);
        let named = accessibility_snapshots(window)
            .into_iter()
            .any(|node| node.role() == Some(Role::Button) && node.label() == Some("Save"));
        assert!(named, "the button announces its label");
    });
    app.quit();
    Ok(())
}
