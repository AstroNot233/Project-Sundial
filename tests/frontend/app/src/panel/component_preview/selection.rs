// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{cell::RefCell, rc::Rc};

use axlauncher_ui::{
    AppContext, Context, Entity, IconName, IndexPath, IntoElement, Palette, ParentElement,
    QuietTabs, Render, Role, SearchableVec, Select, SelectState, Styled, Window, WindowOptions,
    accessibility_snapshots, div, kit,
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

const VERSIONS: [&str; 40] = [
    "26.4-snapshot-4",
    "26.4-snapshot-3",
    "26.4-snapshot-2",
    "26.4-snapshot-1",
    "26.3",
    "26.3-rc-3",
    "26.3-rc-2",
    "26.3-rc-1",
    "26.3-pre-3",
    "26.3-pre-2",
    "26.3-pre-1",
    "26.2",
    "26.1",
    "25.4",
    "25.3",
    "25.2",
    "25.1",
    "1.21.11",
    "1.21.10",
    "1.21.9",
    "1.21.8",
    "1.21.7",
    "1.21.6",
    "1.21.5",
    "1.21.4",
    "1.21.3",
    "1.21.2",
    "1.21.1",
    "1.21",
    "1.20.6",
    "1.20.5",
    "1.20.4",
    "1.20.3",
    "1.20.2",
    "1.20.1",
    "1.20",
    "1.19.4",
    "1.19.3",
    "1.19.2",
    "1.19.1",
];

struct LongSelect(Entity<SelectState<SearchableVec<&'static str>>>);

impl Render for LongSelect {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().p_4().child(Select::new(&self.0).w_64())
    }
}

fn long_select(window: &mut Window, cx: &mut Context<'_, LongSelect>) -> LongSelect {
    LongSelect(cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(VERSIONS.to_vec()),
            Some(IndexPath::new(4)),
            window,
            cx,
        )
        .searchable(true)
    }))
}

#[test]
fn a_long_select_keeps_its_scrollbar_inside_the_menu() -> gpui::Result<()> {
    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        Palette::Dark.install(cx);
        kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| long_select(window, cx))
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| window.draw(cx).clear(cx));
    window.update(|window, cx| window.focus_next(cx));
    press(&mut window, "enter");
    let menu = window
        .debug_bounds("quiet-select-menu")
        .expect("the menu opens");
    let rail = window
        .debug_bounds("quiet-select-scrollbar")
        .expect("a long list shows a scrollbar");
    assert!(
        rail.top() >= menu.top() && rail.bottom() <= menu.bottom(),
        "{rail:?} inside {menu:?}"
    );
    assert!(rail.right() <= menu.right(), "{rail:?} inside {menu:?}");
    app.quit();
    Ok(())
}
