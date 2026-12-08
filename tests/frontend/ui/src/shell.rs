// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{Bounds, WindowBounds, size};

#[test]
fn shell_options_keep_the_window_name_and_hand_the_bar_to_the_app() {
    let bounds = Bounds::new(crate::Point::default(), size(px(1200.), px(800.)));
    let options = shell_window_options(
        "Axolotl",
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("axolotl".into()),
            ..Default::default()
        },
    );
    let titlebar = options.titlebar.expect("the shell configures a title bar");
    assert_eq!(
        titlebar.title.as_ref().map(|title| title.as_ref()),
        Some("Axolotl")
    );
    assert!(titlebar.appears_transparent);
    assert_eq!(
        titlebar.traffic_light_position,
        Some(point(TRAFFIC_LIGHT_X, TRAFFIC_LIGHT_Y))
    );
    assert!(options.app_owns_titlebar_drag);
    assert_eq!(options.app_id.as_deref(), Some("axolotl"));
    assert_eq!(options.window_bounds, Some(WindowBounds::Windowed(bounds)));
    let linux = cfg!(target_os = "linux");
    assert_eq!(
        options.window_decorations,
        linux.then_some(crate::WindowDecorations::Client)
    );
}

#[test]
fn caption_buttons_are_nearly_square_on_the_44px_bar() {
    assert_eq!(TITLE_BAR_HEIGHT, px(44.));
    assert!(CONTROL_WIDTH >= TITLE_BAR_HEIGHT && CONTROL_WIDTH - TITLE_BAR_HEIGHT <= px(4.));
    // The 14px traffic lights sit on the bar's center line.
    assert_eq!(TRAFFIC_LIGHT_Y * 2. + px(14.), TITLE_BAR_HEIGHT);
}

#[cfg(feature = "test-support")]
struct FullscreenFixture;

#[cfg(feature = "test-support")]
impl crate::Render for FullscreenFixture {
    fn render(
        &mut self,
        window: &mut Window,
        _: &mut crate::Context<'_, Self>,
    ) -> impl IntoElement {
        div().children(macos_fullscreen_controls(
            window,
            "Close Window",
            "Exit Full Screen",
        ))
    }
}

#[cfg(feature = "test-support")]
#[test]
fn macos_fullscreen_buttons_exit_fullscreen_and_close_the_window() -> crate::kit::Result<()> {
    use crate::kit::{AppContext, TestAppContext, VisualTestContext};

    let app = TestAppContext::single();
    let (handle, _) = app.update(|cx| {
        crate::Palette::Dark.install(cx);
        crate::kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|_| FullscreenFixture)
        })
    })?;
    let mut window = VisualTestContext::from_window(handle, &app);
    window.update(|window, cx| {
        assert!(macos_fullscreen_controls(window, "Close Window", "Exit Full Screen").is_none());
        window.toggle_fullscreen();
        window.draw(cx).clear(cx);
    });
    click_fullscreen_button(&mut window, "Exit Full Screen");
    window.update(|window, cx| {
        assert!(!window.is_fullscreen());
        window.toggle_fullscreen();
        window.draw(cx).clear(cx);
    });
    click_fullscreen_button(&mut window, "Close Window");
    app.update(|cx| assert!(cx.windows().is_empty()));
    app.quit();
    Ok(())
}

#[cfg(feature = "test-support")]
fn click_fullscreen_button(window: &mut crate::kit::VisualTestContext, label: &str) {
    let position = window.update(|window, _| {
        crate::accessibility_snapshots(window)
            .iter()
            .find(|button| {
                button.role() == Some(crate::Role::Button) && button.label() == Some(label)
            })
            .expect("visible fullscreen button")
            .bounds()
            .center()
    });
    window.simulate_click(position, crate::Modifiers::default());
}
