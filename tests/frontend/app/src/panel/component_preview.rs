// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{
    AppContext, Button, ConfirmationKind, Context, ElementId, IntoElement, Label, ParentElement,
    Render, Role, Window, WindowExt, WindowOptions, accessibility_snapshots, div, kit,
    open_quiet_confirmation, open_quiet_dialog, point, px, quiet_popover,
};
use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};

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
